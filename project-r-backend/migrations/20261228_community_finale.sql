-- Community Chapter-Finale multiplayer, competitive, backport and Save the World schema.

CREATE TABLE IF NOT EXISTS server_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    active_chapter_code TEXT NOT NULL DEFAULT 'CH1',
    active_build_version TEXT NOT NULL DEFAULT '10.40',
    active_dll_name TEXT NOT NULL DEFAULT 'ProjectR_GS_v10_40.dll',
    phase INTEGER NOT NULL DEFAULT 1,
    optional_toggle INTEGER NOT NULL DEFAULT 0,
    optional_build_version TEXT,
    archive_sequence INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO server_state (
    id, active_chapter_code, active_build_version, active_dll_name, phase,
    optional_toggle, optional_build_version, archive_sequence, updated_at
) VALUES (
    1, 'CH1', '10.40', 'ProjectR_GS_v10_40.dll', 1, 0, NULL, 0, '2026-12-24T00:00:00Z'
);

CREATE TABLE IF NOT EXISTS season_archives (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sequence INTEGER NOT NULL,
    chapter_code TEXT NOT NULL,
    build_version TEXT NOT NULL,
    dll_name TEXT NOT NULL,
    archived_at TEXT NOT NULL,
    payload_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_season_archives_sequence
    ON season_archives(sequence DESC);

CREATE TABLE IF NOT EXISTS arena_rewards (
    account_id TEXT NOT NULL,
    chapter INTEGER NOT NULL,
    division_tier INTEGER NOT NULL,
    division_name TEXT NOT NULL,
    season_key TEXT NOT NULL DEFAULT '',
    granted_at TEXT NOT NULL,
    template_ids_json TEXT NOT NULL DEFAULT '[]',
    vbucks INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, chapter, division_tier, season_key)
);

CREATE TABLE IF NOT EXISTS arena_urgent_quests (
    account_id TEXT NOT NULL,
    quest_id TEXT NOT NULL,
    progress INTEGER NOT NULL DEFAULT 0,
    target INTEGER NOT NULL DEFAULT 1,
    cycle INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    claimed INTEGER NOT NULL DEFAULT 0,
    reward_vbucks INTEGER NOT NULL DEFAULT 0,
    reward_xp INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (account_id, quest_id)
);

CREATE TABLE IF NOT EXISTS tournament_cups (
    cup_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    year INTEGER NOT NULL,
    month INTEGER NOT NULL,
    chapter INTEGER NOT NULL DEFAULT 1,
    bundle_id TEXT NOT NULL DEFAULT '',
    bundle_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'scheduled',
    max_matches INTEGER NOT NULL DEFAULT 10,
    min_points INTEGER NOT NULL DEFAULT 150,
    top_finishers INTEGER NOT NULL DEFAULT 10,
    starts_at TEXT NOT NULL,
    ends_at TEXT NOT NULL,
    concluded_at TEXT,
    shop_unlock_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_tournament_cups_year_month
    ON tournament_cups(year, month);

CREATE TABLE IF NOT EXISTS tournament_runs (
    cup_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    matches_played INTEGER NOT NULL DEFAULT 0,
    total_points INTEGER NOT NULL DEFAULT 0,
    eliminations INTEGER NOT NULL DEFAULT 0,
    wins INTEGER NOT NULL DEFAULT 0,
    best_placement INTEGER NOT NULL DEFAULT 100,
    is_bot INTEGER NOT NULL DEFAULT 0,
    qualified INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (cup_id, account_id)
);

CREATE INDEX IF NOT EXISTS idx_tournament_runs_cup_points
    ON tournament_runs(cup_id, is_bot, total_points DESC);

CREATE TABLE IF NOT EXISTS tournament_grants (
    account_id TEXT NOT NULL,
    cup_id TEXT NOT NULL,
    bundle_id TEXT NOT NULL,
    grant_kind TEXT NOT NULL,
    template_ids_json TEXT NOT NULL DEFAULT '[]',
    vbucks INTEGER NOT NULL DEFAULT 0,
    gift_box TEXT NOT NULL DEFAULT 'GiftBox:GB_TournamentReward',
    granted_at TEXT NOT NULL,
    PRIMARY KEY (account_id, cup_id, bundle_id, grant_kind)
);

CREATE TABLE IF NOT EXISTS backport_bundles (
    bundle_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    archive_path TEXT NOT NULL,
    file_name TEXT NOT NULL,
    extension TEXT NOT NULL,
    template_ids_json TEXT NOT NULL DEFAULT '[]',
    chapter INTEGER NOT NULL DEFAULT 1,
    min_build_version TEXT NOT NULL DEFAULT '10.40',
    available_on_build INTEGER NOT NULL DEFAULT 0,
    verified_build_version TEXT NOT NULL DEFAULT '',
    pool_tags_json TEXT NOT NULL DEFAULT '[]',
    scanned_at TEXT NOT NULL
);

-- Founding / Starter Pack progression for Save the World.
CREATE TABLE IF NOT EXISTS stw_progression (
    account_id TEXT PRIMARY KEY,
    founder INTEGER NOT NULL DEFAULT 0,
    founder_tier INTEGER NOT NULL DEFAULT 0,
    starter_pack INTEGER NOT NULL DEFAULT 0,
    founder_vbucks_earned INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
