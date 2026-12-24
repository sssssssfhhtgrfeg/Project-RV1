CREATE TABLE IF NOT EXISTS crew_subscriptions (
    account_id TEXT PRIMARY KEY,
    active INTEGER NOT NULL,
    months_subscribed INTEGER NOT NULL,
    last_claimed_ym TEXT NOT NULL,
    active_pack_id TEXT NOT NULL
);
