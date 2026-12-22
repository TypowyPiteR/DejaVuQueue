-- Pamięć podręczna danych gry z klienta League (migracja 2).
CREATE TABLE IF NOT EXISTS game_data (
    key            TEXT PRIMARY KEY,
    json           TEXT NOT NULL,
    fetched_at_ms  INTEGER NOT NULL
);
