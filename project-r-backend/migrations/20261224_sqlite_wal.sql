-- Project R single-source SQLite schema (WAL mode).
-- Applied automatically by DbPool::open on backend startup.

CREATE TABLE IF NOT EXISTS accounts (
    account_id TEXT PRIMARY KEY,
    vault_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS shop_ai (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS shield_telemetry (
    event_id TEXT PRIMARY KEY,
    event_json TEXT NOT NULL,
    timestamp TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS backend_state (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS discord_links (
    discord_id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL UNIQUE,
    username TEXT NOT NULL DEFAULT '',
    global_name TEXT,
    role TEXT NOT NULL DEFAULT 'player',
    is_bot_owner INTEGER NOT NULL DEFAULT 0,
    display_name TEXT NOT NULL,
    linked_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS replay_nonces (
    nonce TEXT PRIMARY KEY,
    used_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS admin_pack_claims (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL,
    discord_id TEXT,
    pack_id TEXT NOT NULL,
    action TEXT NOT NULL,
    actor TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS registry_kv (
    table_name TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (table_name, key)
);

CREATE INDEX IF NOT EXISTS idx_discord_links_account ON discord_links(account_id);
CREATE INDEX IF NOT EXISTS idx_admin_pack_claims_account ON admin_pack_claims(account_id);
CREATE INDEX IF NOT EXISTS idx_registry_kv_table_key ON registry_kv(table_name, key);
