use dashmap::DashMap;
use project_r_shared::{AccountVault, ProgressionMode, ProjectRConfig, ShieldTelemetryEvent, ShopAiCatalog};
use redb::{Database, ReadableTable, TableDefinition};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

const ACCOUNTS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("accounts");
const SHOP_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shop_ai");
const TELEMETRY_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shield_telemetry");
/// General backend state: EULA acceptances, data-router events, access grants,
/// queue state and paired companion devices. Keys are prefixed strings.
const STATE_TABLE: TableDefinition<&str, &str> = TableDefinition::new("backend_state");

pub struct VaultStore {
    db: Database,
    cache: DashMap<String, AccountVault>,
    config: ProjectRConfig,
    mutation_lock: Mutex<()>,
}

impl VaultStore {
    fn is_multiplayer(&self) -> bool {
        self.config.project.is_multiplayer()
    }

    /// Multiplayer edition allows progression mode only. Convert any old unlock_all
    /// vault loaded from a shared/copied database into a fresh progression vault.
    fn enforce_progression_vault(&self, existing: AccountVault) -> AccountVault {
        if !self.is_multiplayer() || existing.progression_mode == ProgressionMode::Progression {
            return existing;
        }
        let mut rebuilt = crate::catalog::build_default_vault(
            &existing.account_id,
            &existing.display_name,
            ProgressionMode::Progression,
            existing.vbucks,
            existing.return_tickets,
        );
        rebuilt.purchase_history = existing.purchase_history;
        rebuilt.claimed_special_packs = existing.claimed_special_packs;
        rebuilt.xp = existing.xp;
        rebuilt.battle_pass_level = existing.battle_pass_level.clamp(1, 200);
        rebuilt
    }

    pub fn open(config: &ProjectRConfig) -> Result<Arc<Self>, String> {
        let db_dir = Path::new(&config.storage.database_dir);
        fs::create_dir_all(db_dir)
            .map_err(|e| format!("Failed to create {}: {e}", db_dir.display()))?;

        let db_path = Path::new(&config.storage.database_file);
        let db = Database::create(db_path)
            .map_err(|e| format!("Failed to open redb {}: {e}", db_path.display()))?;

        // Ensure all tables exist. On an existing database, avoid committing a
        // write transaction at startup: a read check is enough.
        let needs_init = {
            let read_txn = db
                .begin_read()
                .map_err(|e| format!("redb begin_read failed: {e}"))?;
            read_txn.open_table(ACCOUNTS_TABLE).is_err()
                || read_txn.open_table(SHOP_TABLE).is_err()
                || read_txn.open_table(TELEMETRY_TABLE).is_err()
                || read_txn.open_table(STATE_TABLE).is_err()
        };
        if needs_init {
            let write_txn = db
                .begin_write()
                .map_err(|e| format!("redb begin_write failed: {e}"))?;
            {
                let _ = write_txn
                    .open_table(ACCOUNTS_TABLE)
                    .map_err(|e| format!("Failed to init accounts table: {e}"))?;
                let _ = write_txn
                    .open_table(SHOP_TABLE)
                    .map_err(|e| format!("Failed to init shop_ai table: {e}"))?;
                let _ = write_txn
                    .open_table(TELEMETRY_TABLE)
                    .map_err(|e| format!("Failed to init shield_telemetry table: {e}"))?;
                let _ = write_txn
                    .open_table(STATE_TABLE)
                    .map_err(|e| format!("Failed to init backend_state table: {e}"))?;
            }
            write_txn
                .commit()
                .map_err(|e| format!("redb commit failed: {e}"))?;
        }

        let store = Arc::new(Self {
            db,
            cache: DashMap::new(),
            config: config.clone(),
            mutation_lock: Mutex::new(()),
        });

        // Pre-warm default offline account if missing.
        let _ = store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")?;
        Ok(store)
    }

    pub fn get_or_create_account(
        &self,
        account_id: &str,
        display_name: &str,
    ) -> Result<AccountVault, String> {
        if let Some(cached) = self.cache.get(account_id) {
            let value = cached.value().clone();
            drop(cached);
            if self.is_multiplayer() && value.progression_mode != ProgressionMode::Progression {
                let rebuilt = self.enforce_progression_vault(value);
                self.save_account(&rebuilt)?;
                return Ok(rebuilt);
            }
            return Ok(value);
        }

        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(ACCOUNTS_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;

        let existing_json = table
            .get(account_id)
            .map_err(|e| format!("redb get failed: {e}"))?
            .map(|raw| raw.value().to_string());
        drop(table);
        drop(read_txn);

        if let Some(json) = existing_json {
            let vault: AccountVault = serde_json::from_str(&json)
                .map_err(|e| format!("Corrupt vault JSON for {account_id}: {e}"))?;
            let was_unlock_all = vault.progression_mode != ProgressionMode::Progression;
            let vault = self.enforce_progression_vault(vault);
            if self.is_multiplayer() && was_unlock_all {
                // Persist the conversion so an old unlock_all save cannot return.
                self.save_account(&vault)?;
            } else {
                self.cache.insert(account_id.to_string(), vault.clone());
            }
            return Ok(vault);
        }

        let start_mode = if self.is_multiplayer() {
            ProgressionMode::Progression
        } else {
            self.config.project.progression_mode
        };
        let mut vault = crate::catalog::build_default_vault(
            account_id,
            display_name,
            start_mode,
            self.config.economy.starting_vbucks,
            self.config.economy.starting_return_tickets,
        );
        crate::catalog::sync_vault_to_build(&mut vault, &self.config.project.build_version, None);
        self.save_account(&vault)?;
        Ok(vault)
    }

    /// List every account id stored in the redb accounts table.
    pub fn list_account_ids(&self) -> Result<Vec<String>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(ACCOUNTS_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;
        let mut ids = Vec::new();
        for entry in table
            .iter()
            .map_err(|e| format!("redb iter failed: {e}"))?
        {
            let (key, _) = entry.map_err(|e| format!("redb entry failed: {e}"))?;
            ids.push(key.value().to_string());
        }
        Ok(ids)
    }

    pub fn save_account(&self, vault: &AccountVault) -> Result<(), String> {
        let json = serde_json::to_string(vault)
            .map_err(|e| format!("Failed to serialize vault: {e}"))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        {
            let mut table = write_txn
                .open_table(ACCOUNTS_TABLE)
                .map_err(|e| format!("redb open_table failed: {e}"))?;
            table
                .insert(vault.account_id.as_str(), json.as_str())
                .map_err(|e| format!("redb insert failed: {e}"))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        self.cache.insert(vault.account_id.clone(), vault.clone());
        Ok(())
    }

    pub fn mutate_account<F>(
        &self,
        account_id: &str,
        mutator: F,
    ) -> Result<AccountVault, String>
    where
        F: FnOnce(&mut AccountVault) -> Result<(), String>,
    {
        // Serialize read-modify-write mutations so concurrent requests cannot
        // overwrite each other's vault edits.
        let _guard = self.mutation_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut vault = self.get_or_create_account(account_id, "ProjectRUser")?;
        mutator(&mut vault)?;
        if self.is_multiplayer() {
            vault.progression_mode = ProgressionMode::Progression;
        }
        vault.updated_at = chrono::Utc::now();
        self.save_account(&vault)?;
        Ok(vault)
    }

    /// Like `mutate_account`, but skips the redb write and cache refresh when
    /// the mutator reports that nothing changed. Use this for sync-on-read
    /// paths such as OAuth start and profile queries.
    pub fn mutate_account_changed<F>(
        &self,
        account_id: &str,
        mutator: F,
    ) -> Result<AccountVault, String>
    where
        F: FnOnce(&mut AccountVault) -> Result<bool, String>,
    {
        let _guard = self.mutation_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut vault = self.get_or_create_account(account_id, "ProjectRUser")?;
        if mutator(&mut vault)? {
            if self.is_multiplayer() {
                vault.progression_mode = ProgressionMode::Progression;
            }
            vault.updated_at = chrono::Utc::now();
            self.save_account(&vault)?;
        }
        Ok(vault)
    }

    pub fn switch_progression_mode(
        &self,
        account_id: &str,
        mode: ProgressionMode,
    ) -> Result<AccountVault, String> {
        if self.is_multiplayer() && mode != ProgressionMode::Progression {
            return Err("Unlock All is disabled in the multiplayer edition. Only progression mode is allowed.".to_string());
        }
        let _guard = self.mutation_lock.lock().unwrap_or_else(|e| e.into_inner());
        let existing = self.get_or_create_account(account_id, "ProjectRUser")?;
        let mut rebuilt = crate::catalog::build_default_vault(
            &existing.account_id,
            &existing.display_name,
            mode,
            existing.vbucks,
            existing.return_tickets,
        );
        rebuilt.purchase_history = existing.purchase_history;
        rebuilt.claimed_special_packs = existing.claimed_special_packs;
        if mode == ProgressionMode::Progression {
            rebuilt.xp = existing.xp;
            rebuilt.battle_pass_level = existing.battle_pass_level.clamp(1, 200);
        }
        self.save_account(&rebuilt)?;
        Ok(rebuilt)
    }

    pub fn load_shop_catalog(&self) -> Result<Option<ShopAiCatalog>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(SHOP_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;
        if let Some(raw) = table
            .get("current_rotation")
            .map_err(|e| format!("redb get failed: {e}"))?
        {
            let catalog: ShopAiCatalog = serde_json::from_str(raw.value())
                .map_err(|e| format!("Corrupt shop JSON: {e}"))?;
            return Ok(Some(catalog));
        }
        Ok(None)
    }

    pub fn save_shop_catalog(&self, catalog: &ShopAiCatalog) -> Result<(), String> {
        let json = serde_json::to_string(catalog)
            .map_err(|e| format!("Failed to serialize shop catalog: {e}"))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        {
            let mut table = write_txn
                .open_table(SHOP_TABLE)
                .map_err(|e| format!("redb open_table failed: {e}"))?;
            table
                .insert("current_rotation", json.as_str())
                .map_err(|e| format!("redb insert failed: {e}"))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(())
    }

    /// Read one JSON value from the general backend state table.
    pub fn state_get(&self, key: &str) -> Result<Option<serde_json::Value>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(STATE_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;
        match table.get(key).map_err(|e| format!("redb get failed: {e}"))? {
            Some(raw) => {
                let value = serde_json::from_str(raw.value())
                    .map_err(|e| format!("Corrupt backend state JSON for {key}: {e}"))?;
                Ok(Some(value))
            }
            None => Ok(None),
        }
    }

    /// Write one JSON value to the general backend state table.
    pub fn state_put(&self, key: &str, value: &serde_json::Value) -> Result<(), String> {
        let json = serde_json::to_string(value)
            .map_err(|e| format!("Failed to serialize backend state: {e}"))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        {
            let mut table = write_txn
                .open_table(STATE_TABLE)
                .map_err(|e| format!("redb open_table failed: {e}"))?;
            table
                .insert(key, json.as_str())
                .map_err(|e| format!("redb insert failed: {e}"))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(())
    }

    /// Delete one key. Returns true when a value existed.
    pub fn state_delete(&self, key: &str) -> Result<bool, String> {
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        let existed;
        {
            let mut table = write_txn
                .open_table(STATE_TABLE)
                .map_err(|e| format!("redb open_table failed: {e}"))?;
            existed = table
                .remove(key)
                .map_err(|e| format!("redb remove failed: {e}"))?
                .is_some();
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(existed)
    }

    /// List every key/value pair whose key starts with `prefix`.
    pub fn state_list_prefix(&self, prefix: &str) -> Result<Vec<(String, serde_json::Value)>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(STATE_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;
        let mut out = Vec::new();
        for entry in table.iter().map_err(|e| format!("redb iter failed: {e}"))? {
            let (key, val) = entry.map_err(|e| format!("redb entry failed: {e}"))?;
            let key = key.value().to_string();
            if key.starts_with(prefix) {
                if let Ok(value) = serde_json::from_str(val.value()) {
                    out.push((key, value));
                }
            }
        }
        Ok(out)
    }

    pub fn record_shield_event(&self, event: &ShieldTelemetryEvent) -> Result<(), String> {
        let json = serde_json::to_string(event)
            .map_err(|e| format!("Failed to serialize telemetry: {e}"))?;
        let write_txn = self
            .db
            .begin_write()
            .map_err(|e| format!("redb begin_write failed: {e}"))?;
        {
            let mut table = write_txn
                .open_table(TELEMETRY_TABLE)
                .map_err(|e| format!("redb open_table failed: {e}"))?;
            table
                .insert(event.event_id.as_str(), json.as_str())
                .map_err(|e| format!("redb insert failed: {e}"))?;
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;
        Ok(())
    }

    pub fn list_shield_events(&self) -> Result<Vec<ShieldTelemetryEvent>, String> {
        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(TELEMETRY_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;
        let mut out = Vec::new();
        let iter = table.iter().map_err(|e| format!("redb iter failed: {e}"))?;
        for entry in iter {
            let (_, val) = entry.map_err(|e| format!("redb entry failed: {e}"))?;
            if let Ok(evt) = serde_json::from_str::<ShieldTelemetryEvent>(val.value()) {
                out.push(evt);
            }
        }
        out.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        Ok(out)
    }
}


#[cfg(test)]
mod multiplayer_enforcement_tests {
    use super::*;

    fn temp_config(name: &str) -> ProjectRConfig {
        let dir = std::env::temp_dir().join(format!("projectr-mp-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut cfg = ProjectRConfig::default();
        cfg.project.mode = "multiplayer".to_string();
        cfg.project.progression_mode = ProgressionMode::Progression;
        cfg.storage.database_dir = dir.to_string_lossy().to_string();
        cfg.storage.database_file = dir.join("vault.redb").to_string_lossy().to_string();
        cfg
    }

    #[test]
    fn multiplayer_rejects_unlock_all_and_forces_progression() {
        let cfg = temp_config("reject");
        let store = VaultStore::open(&cfg).expect("open store");
        let err = store
            .switch_progression_mode("ProjectR_OfflineUser", ProgressionMode::UnlockAll)
            .expect_err("unlock_all must be rejected in multiplayer");
        assert!(err.contains("Unlock All is disabled"));
        let vault = store.get_or_create_account("ProjectR_OfflineUser", "Player").unwrap();
        assert_eq!(vault.progression_mode, ProgressionMode::Progression);
        let switched = store
            .switch_progression_mode("ProjectR_OfflineUser", ProgressionMode::Progression)
            .unwrap();
        assert_eq!(switched.progression_mode, ProgressionMode::Progression);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn offline_still_allows_unlock_all() {
        let mut cfg = temp_config("offline");
        cfg.project.mode = "offline_single_player".to_string();
        cfg.project.progression_mode = ProgressionMode::UnlockAll;
        let store = VaultStore::open(&cfg).expect("open store");
        let switched = store
            .switch_progression_mode("ProjectR_OfflineUser", ProgressionMode::UnlockAll)
            .unwrap();
        assert_eq!(switched.progression_mode, ProgressionMode::UnlockAll);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }
}
