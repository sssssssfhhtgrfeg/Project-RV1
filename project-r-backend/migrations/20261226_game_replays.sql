-- Fortnite .replay library metadata. Binary payloads (replay.header,
-- checkpoint.*, stream.*, event.*) live on disk under the configured replay
-- directory (<account_id>/<replay_id>/<filename>).
CREATE TABLE IF NOT EXISTS replays (
    replay_id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL,
    session_id TEXT NOT NULL DEFAULT '',
    friendly_name TEXT NOT NULL DEFAULT '',
    playlist_name TEXT NOT NULL DEFAULT '',
    build_version TEXT NOT NULL DEFAULT '',
    changelist INTEGER NOT NULL DEFAULT 0,
    timestamp_utc INTEGER NOT NULL DEFAULT 0,
    length_ms INTEGER NOT NULL DEFAULT 0,
    file_size_bytes INTEGER NOT NULL DEFAULT 0,
    player_count INTEGER NOT NULL DEFAULT 0,
    eliminations INTEGER NOT NULL DEFAULT 0,
    placement INTEGER NOT NULL DEFAULT 0,
    is_corrupted INTEGER NOT NULL DEFAULT 0,
    storage_path TEXT NOT NULL DEFAULT '',
    is_complete INTEGER NOT NULL DEFAULT 0,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_replays_account_id ON replays(account_id);
CREATE INDEX IF NOT EXISTS idx_replays_account_timestamp ON replays(account_id, timestamp_utc DESC);
CREATE INDEX IF NOT EXISTS idx_replays_complete ON replays(account_id, is_complete, is_corrupted);
