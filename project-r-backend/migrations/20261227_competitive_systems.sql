-- Competitive systems: all-chapter FNCS/Monthly Cup bundles, sync queue,
-- recurring events, human-only leaderboards, vault grants, chapter picks,
-- and Arena/Ranked progression. All dates are RFC3339 UTC; booleans are 0/1.

CREATE TABLE IF NOT EXISTS fncs_bundles (
    bundle_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    chapter INTEGER NOT NULL,
    name TEXT NOT NULL,
    set_backend_value TEXT NOT NULL,
    template_ids_json TEXT NOT NULL,
    champion_exclusive_json TEXT NOT NULL DEFAULT '[]',
    aliases_json TEXT NOT NULL DEFAULT '[]',
    source TEXT NOT NULL DEFAULT 'preseeded',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fncs_sync_queue (
    bundle_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    chapter INTEGER NOT NULL,
    name TEXT NOT NULL,
    set_backend_value TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    detected_from TEXT NOT NULL,
    queued_at TEXT NOT NULL,
    processed_at TEXT
);

CREATE TABLE IF NOT EXISTS fncs_events (
    event_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    chapter INTEGER NOT NULL DEFAULT 0,
    name TEXT NOT NULL,
    season_key TEXT NOT NULL,
    bundle_id TEXT NOT NULL,
    prize_vbucks INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'scheduled',
    phase TEXT NOT NULL DEFAULT 'upcoming',
    starts_at TEXT NOT NULL,
    open_qualifiers_start TEXT NOT NULL,
    open_qualifiers_end TEXT NOT NULL,
    semifinals_start TEXT NOT NULL,
    semifinals_end TEXT NOT NULL,
    grand_finals_start TEXT NOT NULL,
    grand_finals_end TEXT NOT NULL,
    concluded_at TEXT,
    shop_unlock_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fncs_standings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL,
    stage TEXT NOT NULL,
    game_index INTEGER NOT NULL DEFAULT 1,
    game_count INTEGER NOT NULL DEFAULT 6,
    account_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    placement INTEGER NOT NULL,
    eliminations INTEGER NOT NULL DEFAULT 0,
    placement_points INTEGER NOT NULL DEFAULT 0,
    elimination_points INTEGER NOT NULL DEFAULT 0,
    total_points INTEGER NOT NULL DEFAULT 0,
    is_bot INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(event_id, stage, account_id, game_index)
);

CREATE INDEX IF NOT EXISTS idx_fncs_standings_event_stage
    ON fncs_standings(event_id, stage, is_bot, total_points DESC);

CREATE TABLE IF NOT EXISTS fncs_grants (
    account_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    bundle_id TEXT NOT NULL,
    grant_kind TEXT NOT NULL,
    template_ids_json TEXT NOT NULL DEFAULT '[]',
    vbucks INTEGER NOT NULL DEFAULT 0,
    granted_at TEXT NOT NULL,
    PRIMARY KEY (account_id, event_id, bundle_id, grant_kind)
);

CREATE TABLE IF NOT EXISTS fncs_chapter_prefs (
    account_id TEXT PRIMARY KEY,
    chapter_preference TEXT NOT NULL DEFAULT 'auto',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS arena_progress (
    account_id TEXT NOT NULL,
    chapter INTEGER NOT NULL,
    mode TEXT NOT NULL,
    hype INTEGER NOT NULL DEFAULT 0,
    division TEXT NOT NULL,
    matches_played INTEGER NOT NULL DEFAULT 0,
    eliminations INTEGER NOT NULL DEFAULT 0,
    wins INTEGER NOT NULL DEFAULT 0,
    is_bot INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (account_id, chapter)
);

CREATE INDEX IF NOT EXISTS idx_arena_progress_chapter_hype
    ON arena_progress(chapter, hype DESC);
