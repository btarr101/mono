CREATE TABLE timeline_sequences (
    game_id TEXT PRIMARY KEY,
    last_seq INTEGER NOT NULL
);

INSERT INTO timeline_sequences (game_id, last_seq)
SELECT game_id, MAX(seq) FROM timeline_events GROUP BY game_id;
