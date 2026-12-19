CREATE TABLE games (
    game_id TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    metadata_json TEXT NOT NULL,
    setup_json TEXT NOT NULL
);

CREATE INDEX games_created_at_idx ON games (created_at DESC, game_id ASC);

CREATE TABLE game_actions (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id TEXT NOT NULL,
    action_id TEXT NOT NULL,
    seat INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    committed_at TEXT NOT NULL
);

CREATE INDEX game_actions_game_seq_idx ON game_actions (game_id, seq);

CREATE TABLE timeline_events (
    game_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    occurred_at TEXT NOT NULL,
    visibility_type TEXT NOT NULL,
    visibility_seat INTEGER,
    payload_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    thought_id INTEGER,
    thought_seat INTEGER,
    PRIMARY KEY (game_id, seq)
);

CREATE INDEX timeline_thoughts_idx ON timeline_events (game_id, thought_seat, thought_id);

CREATE TABLE messages (
    game_id TEXT NOT NULL,
    message_id INTEGER NOT NULL,
    seat INTEGER NOT NULL,
    player_name TEXT NOT NULL,
    text TEXT NOT NULL,
    turn INTEGER NOT NULL,
    phase TEXT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (game_id, message_id)
);

CREATE TABLE thoughts (
    game_id TEXT NOT NULL,
    seat INTEGER NOT NULL,
    thought_id INTEGER NOT NULL,
    text TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (game_id, seat, thought_id)
);
