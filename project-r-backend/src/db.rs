use dashmap::DashMap;
use project_r_shared::{AccountVault, ProgressionMode, ProjectRConfig, ShieldTelemetryEvent, ShopAiCatalog};
use redb::{Database, ReadableTable, TableDefinition};
use std::fs;
use std::path::Path;
use std::sync::Arc;

const ACCOUNTS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("accounts");
const SHOP_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shop_ai");
const TELEMETRY_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shield_telemetry");

pub struct VaultStore {
    db: Database,
    cache: DashMap<String, AccountVault>,
    config: ProjectRConfig,
}

pub fn resolve_isolated_db_path(config: &ProjectRConfig) -> std::path::PathBuf {
    let mode_lower = config.project.mode.to_ascii_lowercase();
    let is_online = mode_lower.contains("online") || mode_lower.contains("multiplayer");
    let configured = Path::new(&config.storage.database_file);
    let db_dir = Path::new(&config.storage.database_dir);

    if is_online {
        if configured
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().contains("online"))
        {
            configured.to_path_buf()
        } else {
            db_dir.join("online_vault.redb")
        }
    } else if configured
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().contains("online"))
    {
        db_dir.join("offline_vault.redb")
    } else {
        configured.to_path_buf()
    }
}

impl VaultStore {
    pub fn open(config: &ProjectRConfig) -> Result<Arc<Self>, String> {
        let db_dir = Path::new(&config.storage.database_dir);
        fs::create_dir_all(db_dir)
            .map_err(|e| format!("Failed to create {}: {e}", db_dir.display()))?;

        let db_path = resolve_isolated_db_path(config);
        let db = Database::create(&db_path)
            .map_err(|e| format!("Failed to open redb {}: {e}", db_path.display()))?;

        // Ensure all tables exist before any read transaction.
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
        }
        write_txn
            .commit()
            .map_err(|e| format!("redb commit failed: {e}"))?;

        let store = Arc::new(Self {
            db,
            cache: DashMap::new(),
            config: config.clone(),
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
            return Ok(cached.value().clone());
        }

        let read_txn = self
            .db
            .begin_read()
            .map_err(|e| format!("redb begin_read failed: {e}"))?;
        let table = read_txn
            .open_table(ACCOUNTS_TABLE)
            .map_err(|e| format!("redb open_table failed: {e}"))?;

        if let Some(raw) = table
            .get(account_id)
            .map_err(|e| format!("redb get failed: {e}"))?
        {
            let vault: AccountVault = serde_json::from_str(raw.value())
                .map_err(|e| format!("Corrupt vault JSON for {account_id}: {e}"))?;
            self.cache.insert(account_id.to_string(), vault.clone());
            return Ok(vault);
        }
        drop(table);
        drop(read_txn);

        let vault = crate::catalog::build_default_vault(
            account_id,
            display_name,
            self.config.project.progression_mode,
            self.config.economy.starting_vbucks,
            self.config.economy.starting_return_tickets,
        );
        self.save_account(&vault)?;
        Ok(vault)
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
        let mut vault = self.get_or_create_account(account_id, "ProjectRUser")?;
        mutator(&mut vault)?;
        vault.updated_at = chrono::Utc::now();
        self.save_account(&vault)?;
        Ok(vault)
    }

    pub fn switch_progression_mode(
        &self,
        account_id: &str,
        mode: ProgressionMode,
    ) -> Result<AccountVault, String> {
        let existing = self.get_or_create_account(account_id, "ProjectRUser")?;
        let mut rebuilt = crate::catalog::build_default_vault(
            &existing.account_id,
            &existing.display_name,
            mode,
            existing.vbucks,
            existing.return_tickets,
        );
        rebuilt.purchase_history = existing.purchase_history;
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
