//! SQLite WAL storage for accounts, profile vaults, shop rotations, backend
//! state, shield telemetry, Discord links, and replay nonces.
//!
//! `DbPool` owns one connection guarded by a mutex. Every write goes through
//! `BEGIN IMMEDIATE` (`TransactionBehavior::Immediate`) with WAL mode,
//! `synchronous=NORMAL`, and `busy_timeout=5000`. Mutations read and write the
//! vault inside the same transaction, so profile revisions and rewards cannot
//! split or race. There is no second in-memory vault cache.

use chrono::Utc;
use project_r_shared::{
    AccountVault, ProgressionMode, ProjectRConfig, ShieldTelemetryEvent, ShopAiCatalog,
};
use redb::{Database, ReadableTable, TableDefinition};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCHEMA_SQL: &str = include_str!("../migrations/20261224_sqlite_wal.sql");
const CREW_SCHEMA_SQL: &str = include_str!("../migrations/20261225_crew_subscriptions.sql");
const REPLAYS_SCHEMA_SQL: &str = include_str!("../migrations/20261226_game_replays.sql");
const COMPETITIVE_SCHEMA_SQL: &str =
    include_str!("../migrations/20261227_competitive_systems.sql");
const COMMUNITY_FINALE_SCHEMA_SQL: &str =
    include_str!("../migrations/20261228_community_finale.sql");
const SPRITES_AND_LAUNCH_SCHEMA_SQL: &str =
    include_str!("../migrations/20261229_sprites_and_launch.sql");
const MIGRATIONS: &[(i64, &str, &str)] = &[
    (1, "sqlite_wal_base", SCHEMA_SQL),
    (2, "crew_subscriptions", CREW_SCHEMA_SQL),
    (3, "game_replays", REPLAYS_SCHEMA_SQL),
    (4, "competitive_systems", COMPETITIVE_SCHEMA_SQL),
    (5, "community_finale", COMMUNITY_FINALE_SCHEMA_SQL),
    (6, "sprites_and_launch", SPRITES_AND_LAUNCH_SCHEMA_SQL),
];

const LEGACY_VAULT_MARKER: &str = "migration:legacy_vault_redb_imported";
const LEGACY_ACCOUNTS_TABLE: TableDefinition<&str, &str> = TableDefinition::new("accounts");
const LEGACY_SHOP_TABLE: TableDefinition<&str, &str> = TableDefinition::new("shop_ai");
const LEGACY_TELEMETRY_TABLE: TableDefinition<&str, &str> =
    TableDefinition::new("shield_telemetry");
const LEGACY_STATE_TABLE: TableDefinition<&str, &str> = TableDefinition::new("backend_state");

/// SQLite connection wrapper. One connection + mutex avoids `SQLITE_BUSY`
/// storms while WAL still lets external readers inspect the database.
pub struct DbPool {
    conn: Mutex<Connection>,
}

impl DbPool {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        let existed = fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
        let mut conn = Connection::open(path)
            .map_err(|e| format!("Failed to open SQLite {}: {e}", path.display()))?;
        conn.busy_timeout(Duration::from_millis(5000))
            .map_err(|e| format!("SQLite busy_timeout failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\n\
             PRAGMA synchronous = NORMAL;\n\
             PRAGMA busy_timeout = 5000;\n\
             PRAGMA foreign_keys = ON;",
        )
        .map_err(|e| format!("SQLite WAL setup failed: {e}"))?;

        // Versioned migrations: discover applied versions without changing an
        // existing database first, so the backup is taken before any DDL.
        let mut applied: Vec<i64> = Vec::new();
        let has_migrations_table: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
                [],
                |_| Ok(true),
            )
            .optional()
            .map_err(|e| format!("SQLite migration table probe failed: {e}"))?
            .unwrap_or(false);
        if has_migrations_table {
            let mut stmt = conn
                .prepare("SELECT version FROM schema_migrations ORDER BY version")
                .map_err(|e| format!("SQLite migration query failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, i64>(0))
                .map_err(|e| format!("SQLite migration read failed: {e}"))?;
            for row in rows {
                applied.push(row.map_err(|e| format!("SQLite migration row failed: {e}"))?);
            }
        }
        let pending: Vec<&(i64, &str, &str)> = MIGRATIONS
            .iter()
            .filter(|(version, _, _)| !applied.contains(version))
            .collect();
        if !pending.is_empty() && existed {
            let has_user_tables: bool = conn
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' LIMIT 1",
                    [],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| format!("SQLite table probe failed: {e}"))?
                .unwrap_or(false);
            if has_user_tables {
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
                let backup = PathBuf::from(format!("{}.bak", path.display()));
                fs::copy(path, &backup).map_err(|e| {
                    format!(
                        "SQLite pre-migration backup failed ({}): {e}",
                        backup.display()
                    )
                })?;
                tracing::info!(
                    "[ProjectR-Backend] SQLite pre-migration backup written to {}",
                    backup.display()
                );
            }
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (\
                 version INTEGER PRIMARY KEY,\
                 name TEXT NOT NULL,\
                 applied_at TEXT NOT NULL\
             );",
        )
        .map_err(|e| format!("SQLite migration table create failed: {e}"))?;
        for (version, name, sql) in pending {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|e| format!("SQLite migration {version} begin failed: {e}"))?;
            tx.execute_batch(sql)
                .map_err(|e| format!("SQLite migration {version} ({name}) failed: {e}"))?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                params![version, name, Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite migration {version} record failed: {e}"))?;
            tx.commit()
                .map_err(|e| format!("SQLite migration {version} commit failed: {e}"))?;
        }
        let latest = MIGRATIONS.iter().map(|(v, _, _)| *v).max().unwrap_or(0);
        conn.pragma_update(None, "user_version", latest)
            .map_err(|e| format!("SQLite user_version update failed: {e}"))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Run a closure inside a `BEGIN IMMEDIATE` transaction. Commits on `Ok`,
    /// rolls back on `Err`.
    pub fn with_tx<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T, String>,
    {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| format!("SQLite BEGIN IMMEDIATE failed: {e}"))?;
        let out = f(&tx)?;
        tx.commit()
            .map_err(|e| format!("SQLite commit failed: {e}"))?;
        Ok(out)
    }

    pub fn with_read<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&conn)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscordLinkRecord {
    pub discord_id: String,
    pub account_id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub role: String,
    pub is_bot_owner: bool,
    pub display_name: String,
    pub linked_at: i64,
    pub updated_at: i64,
}

pub struct VaultStore {
    pool: DbPool,
    config: ProjectRConfig,
}

fn parse_vault(account_id: &str, raw: &str) -> Result<AccountVault, String> {
    let mut vault = serde_json::from_str::<AccountVault>(raw)
        .map_err(|e| format!("Corrupt vault JSON for {account_id}: {e}"))?;
    let clean = crate::discord_auth::sanitize_display_name(&vault.display_name, account_id);
    if vault.display_name != clean {
        vault.display_name = clean;
    }
    Ok(vault)
}

fn load_account_row(
    tx: &Transaction<'_>,
    account_id: &str,
) -> Result<Option<AccountVault>, String> {
    let raw = tx
        .query_row(
            "SELECT vault_json FROM accounts WHERE account_id = ?1",
            params![account_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| format!("SQLite account read failed: {e}"))?;
    match raw {
        Some(json) => parse_vault(account_id, &json).map(Some),
        None => Ok(None),
    }
}

fn write_account_row(tx: &Transaction<'_>, vault: &AccountVault) -> Result<(), String> {
    let json =
        serde_json::to_string(vault).map_err(|e| format!("Failed to serialize vault: {e}"))?;
    tx.execute(
        "INSERT INTO accounts (account_id, vault_json, updated_at) VALUES (?1, ?2, ?3)\n\
         ON CONFLICT(account_id) DO UPDATE SET vault_json = excluded.vault_json, updated_at = excluded.updated_at",
        params![vault.account_id, json, Utc::now().to_rfc3339()],
    )
    .map_err(|e| format!("SQLite account write failed: {e}"))?;
    Ok(())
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
        rebuilt.stw_hero_xp = existing.stw_hero_xp;
        rebuilt.stw_venture_xp = existing.stw_venture_xp;
        rebuilt.stw_schematics = existing.stw_schematics;
        rebuilt
    }

    fn new_account_vault(&self, account_id: &str, display_name: &str) -> AccountVault {
        let start_mode = if self.is_multiplayer() {
            ProgressionMode::Progression
        } else {
            self.config.project.progression_mode
        };
        let clean_name = crate::discord_auth::sanitize_display_name(display_name, account_id);
        let mut vault = crate::catalog::build_default_vault(
            account_id,
            &clean_name,
            start_mode,
            self.config.economy.starting_vbucks,
            self.config.economy.starting_return_tickets,
        );
        crate::catalog::sync_vault_to_build(&mut vault, &self.config.project.build_version, None);
        vault
    }

    fn load_or_create_in_tx(
        &self,
        tx: &Transaction<'_>,
        account_id: &str,
        display_name: &str,
    ) -> Result<AccountVault, String> {
        if let Some(mut existing) = load_account_row(tx, account_id)? {
            let was_unlock_all = existing.progression_mode != ProgressionMode::Progression;
            if self.is_multiplayer() && was_unlock_all {
                existing = self.enforce_progression_vault(existing);
                write_account_row(tx, &existing)?;
            }
            return Ok(existing);
        }
        let vault = self.new_account_vault(account_id, display_name);
        write_account_row(tx, &vault)?;
        Ok(vault)
    }

    pub fn open(config: &ProjectRConfig) -> Result<Arc<Self>, String> {
        // Offline and online multiplayer own separate SQLite databases, so a
        // profile/shop-history row can never bleed across the mode boundary.
        let mode = config.storage.effective_mode(&config.project);
        let db_path = config.storage.database_path(mode);
        let db_dir = db_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        fs::create_dir_all(&db_dir)
            .map_err(|e| format!("Failed to create {}: {e}", db_dir.display()))?;
        // Seamless upgrade from the older SQLite filename. WAL/SHM siblings
        // are renamed with the main file so committed rows are preserved.
        let legacy_sqlite = db_dir.join("project_r.sqlite");
        if !db_path.exists() && legacy_sqlite.is_file() {
            for (from, to) in [
                (legacy_sqlite.clone(), db_path.clone()),
                (
                    PathBuf::from(format!("{}-wal", legacy_sqlite.display())),
                    PathBuf::from(format!("{}-wal", db_path.display())),
                ),
                (
                    PathBuf::from(format!("{}-shm", legacy_sqlite.display())),
                    PathBuf::from(format!("{}-shm", db_path.display())),
                ),
            ] {
                if from.exists() {
                    fs::rename(&from, &to).map_err(|e| {
                        format!(
                            "Failed to migrate {} to {}: {e}",
                            from.display(),
                            to.display()
                        )
                    })?;
                }
            }
            tracing::info!(
                "[ProjectR-Backend] Migrated legacy SQLite filename {} to {}",
                legacy_sqlite.display(),
                db_path.display()
            );
        }
        let pool = DbPool::open(&db_path)?;
        let store = Arc::new(Self {
            pool,
            config: config.clone(),
        });
        store.import_legacy_redb(config)?;
        // Pre-warm the local default account if missing.
        let _ = store.get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")?;
        Ok(store)
    }

    /// One-time import of the legacy `projectr_vault.redb` file configured in
    /// `storage.database_file` into the SQLite WAL tables. Existing SQLite rows
    /// win (`INSERT OR IGNORE`), a marker row makes the import single-shot, and
    /// the redb file is renamed after the transaction commits.
    fn import_legacy_redb(&self, config: &ProjectRConfig) -> Result<(), String> {
        if self.state_get(LEGACY_VAULT_MARKER)?.is_some() {
            return Ok(());
        }
        let configured_raw = config.storage.database_file.trim();
        let db_dir_raw = config.storage.database_dir.trim();
        if configured_raw.is_empty() || db_dir_raw.is_empty() {
            return Ok(());
        }
        let configured = Path::new(configured_raw);
        let db_dir = Path::new(db_dir_raw);
        let trim_dot = |p: &Path| {
            p.strip_prefix(".")
                .map(Path::to_path_buf)
                .unwrap_or_else(|_| p.to_path_buf())
        };
        // Only migrate a redb file that lives beside the SQLite database_dir;
        // this keeps test stores and custom overrides from importing an
        // unrelated file.
        if configured.extension().and_then(|ext| ext.to_str()) != Some("redb")
            || configured.parent().map(trim_dot) != Some(trim_dot(db_dir))
            || !configured.is_file()
        {
            return Ok(());
        }
        let legacy_path = configured.to_path_buf();
        let db = Database::open(&legacy_path).map_err(|e| {
            format!(
                "Failed to open legacy vault redb {}: {e}",
                legacy_path.display()
            )
        })?;
        let mut accounts: Vec<(String, String)> = Vec::new();
        let mut shop_rows: Vec<(String, String)> = Vec::new();
        let mut telemetry_rows: Vec<(String, String, String)> = Vec::new();
        let mut state_rows: Vec<(String, String)> = Vec::new();
        {
            let read_txn = db
                .begin_read()
                .map_err(|e| format!("Legacy vault redb begin_read failed: {e}"))?;
            if let Ok(table) = read_txn.open_table(LEGACY_ACCOUNTS_TABLE) {
                for entry in table
                    .iter()
                    .map_err(|e| format!("Legacy redb accounts scan failed: {e}"))?
                {
                    let (key, value) =
                        entry.map_err(|e| format!("Legacy redb accounts read failed: {e}"))?;
                    let value = value.value().to_string();
                    serde_json::from_str::<serde_json::Value>(&value).map_err(|e| {
                        format!("Corrupt legacy vault account {}: {e}", key.value())
                    })?;
                    accounts.push((key.value().to_string(), value));
                }
            }
            if let Ok(table) = read_txn.open_table(LEGACY_SHOP_TABLE) {
                for entry in table
                    .iter()
                    .map_err(|e| format!("Legacy redb shop scan failed: {e}"))?
                {
                    let (key, value) =
                        entry.map_err(|e| format!("Legacy redb shop read failed: {e}"))?;
                    let value = value.value().to_string();
                    serde_json::from_str::<serde_json::Value>(&value).map_err(|e| {
                        format!("Corrupt legacy vault shop row {}: {e}", key.value())
                    })?;
                    shop_rows.push((key.value().to_string(), value));
                }
            }
            if let Ok(table) = read_txn.open_table(LEGACY_TELEMETRY_TABLE) {
                for entry in table
                    .iter()
                    .map_err(|e| format!("Legacy redb telemetry scan failed: {e}"))?
                {
                    let (key, value) =
                        entry.map_err(|e| format!("Legacy redb telemetry read failed: {e}"))?;
                    let event_id = key.value().to_string();
                    let event_json = value.value().to_string();
                    let timestamp = serde_json::from_str::<serde_json::Value>(&event_json)
                        .ok()
                        .and_then(|v| {
                            v.get("timestamp")
                                .and_then(|t| t.as_str())
                                .map(ToString::to_string)
                        })
                        .unwrap_or_else(|| Utc::now().to_rfc3339());
                    telemetry_rows.push((event_id, event_json, timestamp));
                }
            }
            if let Ok(table) = read_txn.open_table(LEGACY_STATE_TABLE) {
                for entry in table
                    .iter()
                    .map_err(|e| format!("Legacy redb state scan failed: {e}"))?
                {
                    let (key, value) =
                        entry.map_err(|e| format!("Legacy redb state read failed: {e}"))?;
                    let value = value.value().to_string();
                    serde_json::from_str::<serde_json::Value>(&value).map_err(|e| {
                        format!("Corrupt legacy vault state row {}: {e}", key.value())
                    })?;
                    state_rows.push((key.value().to_string(), value));
                }
            }
        }
        drop(db);
        let now = Utc::now().to_rfc3339();
        let account_count = accounts.len();
        self.pool.with_tx(|tx| {
            for (account_id, vault_json) in &accounts {
                tx.execute(
                    "INSERT OR IGNORE INTO accounts (account_id, vault_json, updated_at) VALUES (?1, ?2, ?3)",
                    params![account_id, vault_json, now.as_str()],
                )
                .map_err(|e| format!("SQLite legacy account import failed: {e}"))?;
            }
            for (key, value_json) in &shop_rows {
                tx.execute(
                    "INSERT OR IGNORE INTO shop_ai (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
                    params![key, value_json, now.as_str()],
                )
                .map_err(|e| format!("SQLite legacy shop import failed: {e}"))?;
            }
            for (event_id, event_json, timestamp) in &telemetry_rows {
                tx.execute(
                    "INSERT OR IGNORE INTO shield_telemetry (event_id, event_json, timestamp) VALUES (?1, ?2, ?3)",
                    params![event_id, event_json, timestamp],
                )
                .map_err(|e| format!("SQLite legacy telemetry import failed: {e}"))?;
            }
            for (key, value_json) in &state_rows {
                tx.execute(
                    "INSERT OR IGNORE INTO backend_state (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
                    params![key, value_json, now.as_str()],
                )
                .map_err(|e| format!("SQLite legacy state import failed: {e}"))?;
            }
            tx.execute(
                "INSERT OR IGNORE INTO backend_state (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
                params![LEGACY_VAULT_MARKER, "\"1\"", now.as_str()],
            )
            .map_err(|e| format!("SQLite legacy migration marker failed: {e}"))?;
            Ok(())
        })?;
        let migrated_path = legacy_path.with_extension("redb.migrated");
        match fs::rename(&legacy_path, &migrated_path) {
            Ok(()) => tracing::info!(
                "[ProjectR-Backend] Imported legacy vault redb ({account_count} accounts) into SQLite WAL and renamed {}",
                legacy_path.display()
            ),
            Err(err) => tracing::warn!(
                "[ProjectR-Backend] Imported legacy vault redb ({account_count} accounts) into SQLite WAL; could not rename {}: {err}",
                legacy_path.display()
            ),
        }
        Ok(())
    }

    pub fn db(&self) -> &DbPool {
        &self.pool
    }

    pub fn get_or_create_account(
        &self,
        account_id: &str,
        display_name: &str,
    ) -> Result<AccountVault, String> {
        self.pool
            .with_tx(|tx| self.load_or_create_in_tx(tx, account_id, display_name))
    }

    /// Read one account without creating it.
    pub fn get_account(&self, account_id: &str) -> Result<Option<AccountVault>, String> {
        self.pool.with_read(|conn| {
            let raw = conn
                .query_row(
                    "SELECT vault_json FROM accounts WHERE account_id = ?1",
                    params![account_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite account read failed: {e}"))?;
            match raw {
                Some(json) => parse_vault(account_id, &json).map(Some),
                None => Ok(None),
            }
        })
    }

    /// List every account id stored in the accounts table.
    pub fn list_account_ids(&self) -> Result<Vec<String>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare("SELECT account_id FROM accounts ORDER BY account_id")
                .map_err(|e| format!("SQLite prepare failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| format!("SQLite query failed: {e}"))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row.map_err(|e| format!("SQLite row failed: {e}"))?);
            }
            Ok(ids)
        })
    }

    /// Return every stored account vault (admin pack visibility and claims).
    pub fn list_account_vaults(&self) -> Result<Vec<AccountVault>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare("SELECT account_id, vault_json FROM accounts ORDER BY account_id")
                .map_err(|e| format!("SQLite prepare failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| format!("SQLite query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                let (account_id, json) = row.map_err(|e| format!("SQLite row failed: {e}"))?;
                out.push(parse_vault(&account_id, &json)?);
            }
            Ok(out)
        })
    }

    #[allow(dead_code)]
    pub fn save_account(&self, vault: &AccountVault) -> Result<(), String> {
        self.pool.with_tx(|tx| write_account_row(tx, vault))
    }

    /// Atomic read-modify-write in one `BEGIN IMMEDIATE` transaction.
    pub fn mutate_account<F>(&self, account_id: &str, mutator: F) -> Result<AccountVault, String>
    where
        F: FnOnce(&mut AccountVault) -> Result<(), String>,
    {
        self.pool.with_tx(|tx| {
            let mut vault = self.load_or_create_in_tx(tx, account_id, "ProjectRUser")?;
            mutator(&mut vault)?;
            if self.is_multiplayer() {
                vault.progression_mode = ProgressionMode::Progression;
            }
            vault.updated_at = Utc::now();
            write_account_row(tx, &vault)?;
            Ok(vault)
        })
    }

    /// Like `mutate_account`, but skips the SQLite write when the mutator
    /// reports that nothing changed.
    pub fn mutate_account_changed<F>(
        &self,
        account_id: &str,
        mutator: F,
    ) -> Result<AccountVault, String>
    where
        F: FnOnce(&mut AccountVault) -> Result<bool, String>,
    {
        self.pool.with_tx(|tx| {
            let mut vault = self.load_or_create_in_tx(tx, account_id, "ProjectRUser")?;
            if mutator(&mut vault)? {
                if self.is_multiplayer() {
                    vault.progression_mode = ProgressionMode::Progression;
                }
                vault.updated_at = Utc::now();
                write_account_row(tx, &vault)?;
            }
            Ok(vault)
        })
    }

    pub fn switch_progression_mode(
        &self,
        account_id: &str,
        mode: ProgressionMode,
    ) -> Result<AccountVault, String> {
        if self.is_multiplayer() && mode != ProgressionMode::Progression {
            return Err("Unlock All is disabled in the multiplayer edition. Only progression mode is allowed.".to_string());
        }
        self.pool.with_tx(|tx| {
            let existing = self.load_or_create_in_tx(tx, account_id, "ProjectRUser")?;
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
            rebuilt.updated_at = Utc::now();
            write_account_row(tx, &rebuilt)?;
            Ok(rebuilt)
        })
    }

    pub fn load_shop_catalog(&self) -> Result<Option<ShopAiCatalog>, String> {
        self.pool.with_read(|conn| {
            let raw = conn
                .query_row(
                    "SELECT value_json FROM shop_ai WHERE key = 'current_rotation'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite shop read failed: {e}"))?;
            match raw {
                Some(json) => serde_json::from_str::<ShopAiCatalog>(&json)
                    .map(Some)
                    .map_err(|e| format!("Corrupt shop JSON: {e}")),
                None => Ok(None),
            }
        })
    }

    pub fn save_shop_catalog(&self, catalog: &ShopAiCatalog) -> Result<(), String> {
        let json = serde_json::to_string(catalog)
            .map_err(|e| format!("Failed to serialize shop catalog: {e}"))?;
        self.pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO shop_ai (key, value_json, updated_at) VALUES ('current_rotation', ?1, ?2)\n\
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![json, Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite shop write failed: {e}"))?;
            Ok(())
        })
    }

    pub fn state_get(&self, key: &str) -> Result<Option<serde_json::Value>, String> {
        self.pool.with_read(|conn| {
            let raw = conn
                .query_row(
                    "SELECT value_json FROM backend_state WHERE key = ?1",
                    params![key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite state read failed: {e}"))?;
            match raw {
                Some(json) => serde_json::from_str(&json)
                    .map(Some)
                    .map_err(|e| format!("Corrupt backend state JSON for {key}: {e}")),
                None => Ok(None),
            }
        })
    }

    pub fn state_put(&self, key: &str, value: &serde_json::Value) -> Result<(), String> {
        let json = serde_json::to_string(value)
            .map_err(|e| format!("Failed to serialize backend state: {e}"))?;
        self.pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO backend_state (key, value_json, updated_at) VALUES (?1, ?2, ?3)\n\
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![key, json, Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite state write failed: {e}"))?;
            Ok(())
        })
    }

    pub fn state_delete(&self, key: &str) -> Result<bool, String> {
        self.pool.with_tx(|tx| {
            let changed = tx
                .execute("DELETE FROM backend_state WHERE key = ?1", params![key])
                .map_err(|e| format!("SQLite state delete failed: {e}"))?;
            Ok(changed > 0)
        })
    }

    /// Atomically read and delete one JSON state value inside a single
    /// `BEGIN IMMEDIATE` transaction. Returns `None` when the key is absent.
    /// Used for one-time nonces (OAuth state, replays) so two concurrent
    /// callers can never consume the same entry.
    pub fn state_take(&self, key: &str) -> Result<Option<serde_json::Value>, String> {
        self.pool.with_tx(|tx| {
            let raw = tx
                .query_row(
                    "SELECT value_json FROM backend_state WHERE key = ?1",
                    params![key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite state read failed: {e}"))?;
            let Some(raw) = raw else {
                return Ok(None);
            };
            tx.execute("DELETE FROM backend_state WHERE key = ?1", params![key])
                .map_err(|e| format!("SQLite state delete failed: {e}"))?;
            let value = serde_json::from_str(&raw)
                .map_err(|e| format!("Corrupt backend state JSON for {key}: {e}"))?;
            Ok(Some(value))
        })
    }

    /// Atomically read-modify-write one JSON state value inside a single
    /// `BEGIN IMMEDIATE` transaction. The updater receives the current value
    /// (if any) and returns the replacement value.
    pub fn state_update<F>(&self, key: &str, updater: F) -> Result<serde_json::Value, String>
    where
        F: FnOnce(Option<serde_json::Value>) -> Result<serde_json::Value, String>,
    {
        self.pool.with_tx(|tx| {
            let existing_raw = tx
                .query_row(
                    "SELECT value_json FROM backend_state WHERE key = ?1",
                    params![key],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| format!("SQLite state read failed: {e}"))?;
            let existing = match existing_raw {
                Some(raw) => Some(
                    serde_json::from_str::<serde_json::Value>(&raw)
                        .map_err(|e| format!("Corrupt backend state JSON for {key}: {e}"))?,
                ),
                None => None,
            };
            let next = updater(existing)?;
            let json = serde_json::to_string(&next)
                .map_err(|e| format!("Failed to serialize backend state: {e}"))?;
            tx.execute(
                "INSERT INTO backend_state (key, value_json, updated_at) VALUES (?1, ?2, ?3)\n\
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![key, json, Utc::now().to_rfc3339()],
            )
            .map_err(|e| format!("SQLite state write failed: {e}"))?;
            Ok(next)
        })
    }

    pub fn state_list_prefix(
        &self,
        prefix: &str,
    ) -> Result<Vec<(String, serde_json::Value)>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT key, value_json FROM backend_state WHERE key LIKE ?1 ESCAPE '\\' ORDER BY key",
                )
                .map_err(|e| format!("SQLite prepare failed: {e}"))?;
            let escaped = prefix
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pattern = format!("{escaped}%");
            let rows = stmt
                .query_map(params![pattern], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| format!("SQLite state query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                let (key, json) = row.map_err(|e| format!("SQLite row failed: {e}"))?;
                if let Ok(value) = serde_json::from_str(&json) {
                    out.push((key, value));
                }
            }
            Ok(out)
        })
    }

    pub fn record_shield_event(&self, event: &ShieldTelemetryEvent) -> Result<(), String> {
        let json = serde_json::to_string(event)
            .map_err(|e| format!("Failed to serialize telemetry: {e}"))?;
        self.pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO shield_telemetry (event_id, event_json, timestamp) VALUES (?1, ?2, ?3)\n\
                 ON CONFLICT(event_id) DO UPDATE SET event_json = excluded.event_json, timestamp = excluded.timestamp",
                params![event.event_id, json, event.timestamp.to_rfc3339()],
            )
            .map_err(|e| format!("SQLite telemetry write failed: {e}"))?;
            Ok(())
        })
    }

    pub fn list_shield_events(&self) -> Result<Vec<ShieldTelemetryEvent>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare("SELECT event_json FROM shield_telemetry ORDER BY timestamp DESC")
                .map_err(|e| format!("SQLite prepare failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| format!("SQLite telemetry query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                let json = row.map_err(|e| format!("SQLite row failed: {e}"))?;
                if let Ok(event) = serde_json::from_str::<ShieldTelemetryEvent>(&json) {
                    out.push(event);
                }
            }
            Ok(out)
        })
    }

    // ---------- Discord account links ----------

    fn discord_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DiscordLinkRecord> {
        let mut link = DiscordLinkRecord {
            discord_id: row.get(0)?,
            account_id: row.get(1)?,
            username: row.get(2)?,
            global_name: row.get(3)?,
            role: row.get(4)?,
            is_bot_owner: row.get::<_, i64>(5)? != 0,
            display_name: row.get(6)?,
            linked_at: row.get(7)?,
            updated_at: row.get(8)?,
        };
        link.display_name =
            crate::discord_auth::sanitize_display_name(&link.display_name, &link.account_id);
        Ok(link)
    }

    const DISCORD_COLS: &'static str = "discord_id, account_id, username, global_name, role, is_bot_owner, display_name, linked_at, updated_at";

    pub fn discord_upsert(&self, link: &DiscordLinkRecord) -> Result<(), String> {
        let clean_name =
            crate::discord_auth::sanitize_display_name(&link.display_name, &link.account_id);
        self.pool.with_tx(|tx| {
            // An account can only be linked to one Discord user.
            tx.execute(
                "DELETE FROM discord_links WHERE account_id = ?1 AND discord_id <> ?2",
                params![link.account_id, link.discord_id],
            )
            .map_err(|e| format!("SQLite discord link cleanup failed: {e}"))?;
            tx.execute(
                "INSERT INTO discord_links (discord_id, account_id, username, global_name, role, is_bot_owner, display_name, linked_at, updated_at)\n\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)\n\
                 ON CONFLICT(discord_id) DO UPDATE SET account_id = excluded.account_id, username = excluded.username,\n\
                 global_name = excluded.global_name, role = excluded.role, is_bot_owner = excluded.is_bot_owner,\n\
                 display_name = excluded.display_name, updated_at = excluded.updated_at",
                params![
                    link.discord_id,
                    link.account_id,
                    link.username,
                    link.global_name,
                    link.role,
                    if link.is_bot_owner { 1_i64 } else { 0_i64 },
                    clean_name,
                    link.linked_at,
                    link.updated_at
                ],
            )
            .map_err(|e| format!("SQLite discord link write failed: {e}"))?;
            Ok(())
        })
    }

    pub fn discord_get_by_discord_id(
        &self,
        discord_id: &str,
    ) -> Result<Option<DiscordLinkRecord>, String> {
        self.pool.with_read(|conn| {
            conn.query_row(
                &format!(
                    "SELECT {} FROM discord_links WHERE discord_id = ?1",
                    Self::DISCORD_COLS
                ),
                params![discord_id],
                Self::discord_row,
            )
            .optional()
            .map_err(|e| format!("SQLite discord read failed: {e}"))
        })
    }

    pub fn discord_get_by_account_id(
        &self,
        account_id: &str,
    ) -> Result<Option<DiscordLinkRecord>, String> {
        self.pool.with_read(|conn| {
            conn.query_row(
                &format!(
                    "SELECT {} FROM discord_links WHERE account_id = ?1",
                    Self::DISCORD_COLS
                ),
                params![account_id],
                Self::discord_row,
            )
            .optional()
            .map_err(|e| format!("SQLite discord read failed: {e}"))
        })
    }

    pub fn discord_list(&self) -> Result<Vec<DiscordLinkRecord>, String> {
        self.pool.with_read(|conn| {
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {} FROM discord_links ORDER BY linked_at DESC",
                    Self::DISCORD_COLS
                ))
                .map_err(|e| format!("SQLite prepare failed: {e}"))?;
            let rows = stmt
                .query_map([], Self::discord_row)
                .map_err(|e| format!("SQLite discord query failed: {e}"))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| format!("SQLite row failed: {e}"))?);
            }
            Ok(out)
        })
    }

    /// Update a display name in the account vault and mirror it to the linked
    /// Discord record. Bumps common_core/athena revisions in the same tx.
    pub fn update_account_display_name(
        &self,
        account_id: &str,
        display_name: &str,
    ) -> Result<AccountVault, String> {
        let clean_name = crate::discord_auth::sanitize_display_name(display_name, account_id);
        let updated = self.pool.with_tx(|tx| {
            let mut vault = self.load_or_create_in_tx(tx, account_id, &clean_name)?;
            vault.display_name = clean_name.clone();
            let now = Utc::now();
            for profile_id in ["athena", "common_core"] {
                if let Some(profile) = vault.profiles.get_mut(profile_id) {
                    profile.rvn += 1;
                    profile.command_revision += 1;
                    profile.updated = now;
                }
            }
            vault.updated_at = now;
            write_account_row(tx, &vault)?;
            tx.execute(
                "UPDATE discord_links SET display_name = ?1, updated_at = ?2 WHERE account_id = ?3",
                params![clean_name.as_str(), now.timestamp(), account_id],
            )
            .map_err(|e| format!("SQLite discord display_name update failed: {e}"))?;
            Ok(vault)
        })?;
        Ok(updated)
    }

    // ---------- Replay nonces ----------

    /// Return `true` once per nonce within `ttl_secs`; `false` for a replay.
    pub fn consume_nonce(&self, nonce: &str, ttl_secs: i64) -> Result<bool, String> {
        let now = Utc::now().timestamp();
        self.pool.with_tx(|tx| {
            let cutoff = now - ttl_secs.max(1);
            tx.execute(
                "DELETE FROM replay_nonces WHERE used_at < ?1",
                params![cutoff],
            )
            .map_err(|e| format!("SQLite nonce cleanup failed: {e}"))?;
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT used_at FROM replay_nonces WHERE nonce = ?1",
                    params![nonce],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("SQLite nonce read failed: {e}"))?;
            if exists.is_some() {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO replay_nonces (nonce, used_at) VALUES (?1, ?2)",
                params![nonce, now],
            )
            .map_err(|e| format!("SQLite nonce write failed: {e}"))?;
            Ok(true)
        })
    }

    pub fn log_admin_pack_action(
        &self,
        account_id: &str,
        discord_id: Option<&str>,
        pack_id: &str,
        action: &str,
        actor: &str,
    ) -> Result<(), String> {
        let now = Utc::now().timestamp();
        self.pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO admin_pack_claims (account_id, discord_id, pack_id, action, actor, created_at)\n\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![account_id, discord_id, pack_id, action, actor, now],
            )
            .map_err(|e| format!("SQLite admin pack log failed: {e}"))?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod multiplayer_enforcement_tests {
    use super::*;
    use std::sync::Arc;

    fn temp_config(name: &str) -> ProjectRConfig {
        let dir = std::env::temp_dir().join(format!(
            "projectr-mp-test-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let _ = fs::remove_dir_all(&dir);
        let mut cfg = ProjectRConfig::default();
        cfg.project.mode = "multiplayer".to_string();
        cfg.project.progression_mode = ProgressionMode::Progression;
        cfg.storage.database_dir = dir.to_string_lossy().to_string();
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
        let vault = store
            .get_or_create_account("ProjectR_OfflineUser", "Player")
            .expect("load default account");
        assert_eq!(vault.progression_mode, ProgressionMode::Progression);
        let switched = store
            .switch_progression_mode("ProjectR_OfflineUser", ProgressionMode::Progression)
            .expect("progression allowed");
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
            .expect("unlock_all allowed offline");
        assert_eq!(switched.progression_mode, ProgressionMode::UnlockAll);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn replay_nonce_is_consumed_once_only() {
        let cfg = temp_config("nonce-replay");
        let store = VaultStore::open(&cfg).expect("open store");
        assert!(store
            .consume_nonce("reward-nonce-12345", 3600)
            .expect("first use"));
        assert!(!store
            .consume_nonce("reward-nonce-12345", 3600)
            .expect("replay check"));
        // A different nonce is still accepted.
        assert!(store
            .consume_nonce("reward-nonce-67890", 3600)
            .expect("other nonce"));
        // Restart persists used nonces, so a replay after restart is blocked.
        drop(store);
        let reopened = VaultStore::open(&cfg).expect("reopen store");
        assert!(!reopened
            .consume_nonce("reward-nonce-12345", 3600)
            .expect("replay after restart"));
        drop(reopened);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn sqlite_wal_concurrent_writes_keep_zero_busy_and_no_rvn_drift() {
        let mut cfg = temp_config("concurrent");
        cfg.project.mode = "offline_single_player".to_string();
        cfg.project.progression_mode = ProgressionMode::Progression;
        let store = VaultStore::open(&cfg).expect("open store");
        let wal_mode: String = store
            .db()
            .with_read(|conn| {
                conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))
                    .map_err(|e| e.to_string())
            })
            .expect("read journal mode");
        assert_eq!(wal_mode.to_ascii_lowercase(), "wal");

        let seeded = store
            .mutate_account("concurrent_player", |vault| {
                vault.battle_stars = 0;
                Ok(())
            })
            .expect("seed account");
        let base_athena_rvn = seeded.profiles["athena"].rvn;
        let base_core_rvn = seeded.profiles["common_core"].rvn;

        let threads = 8;
        let per_thread = 25;
        let mut handles = Vec::new();
        for _ in 0..threads {
            let store = Arc::clone(&store);
            handles.push(std::thread::spawn(move || -> Result<(), String> {
                for _ in 0..per_thread {
                    store.mutate_account("concurrent_player", |vault| {
                        vault.battle_stars = vault.battle_stars.saturating_add(1);
                        let now = Utc::now();
                        for profile_id in ["athena", "common_core"] {
                            if let Some(profile) = vault.profiles.get_mut(profile_id) {
                                profile.rvn += 1;
                                profile.command_revision += 1;
                                profile.updated = now;
                            }
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            }));
        }
        for handle in handles {
            handle.join().expect("worker thread").expect("mutate");
        }
        let final_vault = store
            .get_or_create_account("concurrent_player", "Concurrent")
            .expect("reload");
        let expected = (threads * per_thread) as u32;
        assert_eq!(final_vault.battle_stars, expected);
        assert_eq!(
            final_vault.profiles["athena"].rvn,
            base_athena_rvn + u64::from(expected)
        );
        assert_eq!(
            final_vault.profiles["common_core"].rvn,
            base_core_rvn + u64::from(expected)
        );
        assert_eq!(
            final_vault.profiles["common_core"].command_revision,
            seeded.profiles["common_core"].command_revision + u64::from(expected)
        );
        drop(store);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn state_prefix_escapes_wildcards_and_state_update_is_atomic() {
        let cfg = temp_config("state-escape");
        let store = VaultStore::open(&cfg).expect("open store");
        store
            .state_put("ns_with_under:key%1", &serde_json::json!({ "ok": true }))
            .expect("seed escaped key");
        store
            .state_put("nsXwithXunder:key%1", &serde_json::json!({ "ok": false }))
            .expect("seed wildcard decoy");
        let rows = store.state_list_prefix("ns_with_under:").expect("list");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "ns_with_under:key%1");

        let bump = |key: &str| {
            store.state_update(key, |current| {
                let n = current
                    .and_then(|v| v.get("n").and_then(|n| n.as_u64()))
                    .unwrap_or(0);
                Ok(serde_json::json!({ "n": n + 1 }))
            })
        };
        assert_eq!(bump("counter:test").expect("first update")["n"], 1);
        assert_eq!(bump("counter:test").expect("second update")["n"], 2);
        drop(store);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn legacy_vault_redb_is_imported_once_and_renamed() {
        let mut cfg = temp_config("legacy-vault");
        cfg.project.mode = "offline_single_player".to_string();
        let dir = std::path::PathBuf::from(&cfg.storage.database_dir);
        fs::create_dir_all(&dir).expect("create temp data dir");
        let legacy_path = dir.join("projectr_vault.redb");
        cfg.storage.database_file = legacy_path.to_string_lossy().to_string();
        let mut legacy_vault = crate::catalog::build_default_vault(
            "legacy_user",
            "Legacy",
            ProgressionMode::UnlockAll,
            0,
            0,
        );
        legacy_vault.vbucks = 123;
        let vault_json = serde_json::to_string(&legacy_vault).expect("serialize legacy vault");
        {
            let db = Database::create(&legacy_path).expect("create legacy redb");
            let write = db.begin_write().expect("begin write");
            {
                let mut accounts = write
                    .open_table(LEGACY_ACCOUNTS_TABLE)
                    .expect("open legacy accounts");
                accounts
                    .insert("legacy_user", vault_json.as_str())
                    .expect("insert legacy account");
            }
            write.commit().expect("commit legacy redb");
        }

        let store = VaultStore::open(&cfg).expect("open store");
        let imported = store
            .get_account("legacy_user")
            .expect("read imported account")
            .expect("legacy account was imported");
        assert_eq!(imported.vbucks, 123);
        assert!(!legacy_path.exists());
        assert!(dir.join("projectr_vault.redb.migrated").is_file());
        assert!(store
            .state_get(LEGACY_VAULT_MARKER)
            .expect("read marker")
            .is_some());
        drop(store);
        // A second open skips the import and keeps the imported data.
        let reopened = VaultStore::open(&cfg).expect("reopen store");
        assert!(reopened
            .get_account("legacy_user")
            .expect("read after reopen")
            .is_some());
        drop(reopened);
        let _ = fs::remove_dir_all(&cfg.storage.database_dir);
    }

    #[test]
    fn versioned_migration_backs_up_existing_database_once() {
        let dir = std::env::temp_dir().join(format!(
            "projectr_migration_backup_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("projectr.db");
        {
            let conn = Connection::open(&path).expect("create legacy db");
            conn.execute_batch(
                "CREATE TABLE accounts (account_id TEXT PRIMARY KEY, vault_json TEXT NOT NULL, updated_at TEXT NOT NULL);\
                 INSERT INTO accounts VALUES ('old_user', '{}', '2026-01-01T00:00:00Z');",
            )
            .expect("seed legacy schema");
        }
        let pool = DbPool::open(&path).expect("open with migrations");
        let backup = PathBuf::from(format!("{}.bak", path.display()));
        assert!(backup.is_file(), "pre-migration backup must exist");
        let (version, name): (i64, String) = pool
            .with_read(|conn| {
                conn.query_row(
                    "SELECT version, name FROM schema_migrations ORDER BY version DESC LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|e| e.to_string())
            })
            .expect("migration row");
        assert_eq!(version, MIGRATIONS.last().map(|m| m.0).unwrap_or(0));
        assert_eq!(name, MIGRATIONS.last().map(|m| m.1).unwrap_or(""));
        drop(pool);
        // A second open has no pending migrations and keeps the same schema.
        let reopened = DbPool::open(&path).expect("reopen");
        let applied: i64 = reopened
            .with_read(|conn| {
                conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                    row.get(0)
                })
                .map_err(|e| e.to_string())
            })
            .expect("count migrations");
        assert_eq!(applied, MIGRATIONS.len() as i64);
        drop(reopened);
        let _ = fs::remove_dir_all(&dir);
    }
}
