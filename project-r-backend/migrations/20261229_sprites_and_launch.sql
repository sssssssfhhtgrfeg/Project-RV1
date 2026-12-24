-- Sprite Collection / Dust persistence, server policy, migration ledger and
-- launch-year state for the December 2026 live launch.

CREATE TABLE IF NOT EXISTS player_sprite_collection (
    account_id TEXT NOT NULL,
    sprite_id TEXT NOT NULL,
    variant TEXT NOT NULL DEFAULT 'Base',
    mastered_count INTEGER NOT NULL DEFAULT 0,
    current_level INTEGER NOT NULL DEFAULT 1,
    is_active_summon INTEGER NOT NULL DEFAULT 0,
    needs_dust_resummon INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (account_id, sprite_id, variant)
);

CREATE TABLE IF NOT EXISTS player_sprite_dust (
    account_id TEXT PRIMARY KEY,
    sprite_dust INTEGER NOT NULL DEFAULT 0,
    portable_extractors INTEGER NOT NULL DEFAULT 1,
    daily_station_claims TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS server_configs (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    motd TEXT NOT NULL DEFAULT '',
    rules_json TEXT NOT NULL DEFAULT '[]',
    xp_rate REAL NOT NULL DEFAULT 1.0,
    allow_teammate_sprite_steal INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS match_ledger (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    match_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    vbucks_delta INTEGER NOT NULL DEFAULT 0,
    xp_delta INTEGER NOT NULL DEFAULT 0,
    crown_wins_delta INTEGER NOT NULL DEFAULT 0,
    rolled_back INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS account_migrations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_account TEXT NOT NULL,
    target_account TEXT NOT NULL,
    dry_run_hash TEXT NOT NULL,
    summary_json TEXT NOT NULL,
    migrated_at TEXT NOT NULL
);

ALTER TABLE server_state ADD COLUMN chapter_started_at TEXT;
ALTER TABLE server_state ADD COLUMN chapter_ends_at TEXT;
ALTER TABLE server_state ADD COLUMN ranked_split_index INTEGER NOT NULL DEFAULT 0;
ALTER TABLE fncs_grants ADD COLUMN archived_sequence INTEGER NOT NULL DEFAULT 0;
UPDATE server_state SET chapter_started_at = COALESCE(chapter_started_at, strftime('%Y-%m-%dT%H:%M:%SZ','now')),
    chapter_ends_at = COALESCE(chapter_ends_at, strftime('%Y-%m-%dT%H:%M:%SZ','now','+31536000 seconds'));
