-- Schemat bazy Déjà Queue (migracja 1). Każda instrukcja jest powtarzalna.

-- Konta, na których grano; właściciel zapisanych meczów.
CREATE TABLE IF NOT EXISTS account (
    puuid         TEXT PRIMARY KEY CHECK (length(puuid) > 0),
    game_name     TEXT NOT NULL DEFAULT '',
    tag_line      TEXT NOT NULL DEFAULT '',
    last_seen_ms  INTEGER NOT NULL
);

-- Każdy gracz, z którym było wspólnego meczu; identyfikatorem jest puuid, nie nazwa.
CREATE TABLE IF NOT EXISTS player (
    puuid          TEXT PRIMARY KEY CHECK (length(puuid) > 0),
    game_name      TEXT NOT NULL DEFAULT '',
    tag_line       TEXT NOT NULL DEFAULT '',
    first_seen_ms  INTEGER NOT NULL,
    last_seen_ms   INTEGER NOT NULL
);

-- Mecz widziany z perspektywy konta; może istnieć jako szkielet bez statystyk.
CREATE TABLE IF NOT EXISTS "match" (
    game_id         INTEGER PRIMARY KEY,
    account_puuid   TEXT NOT NULL REFERENCES account(puuid) ON DELETE CASCADE,
    created_at_ms   INTEGER NOT NULL,
    duration_s      INTEGER,
    queue_id        INTEGER NOT NULL,
    queue_name      TEXT NOT NULL,
    map_id          INTEGER NOT NULL,
    owner_team      INTEGER NOT NULL,
    owner_win       INTEGER,
    game_version    TEXT,
    stats_fetched   INTEGER NOT NULL DEFAULT 0 CHECK (stats_fetched IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_match_account_created
    ON "match" (account_puuid, created_at_ms);

-- Występ gracza w meczu; tylko uczestnicy z puuid (boty nie trafiają do bazy).
CREATE TABLE IF NOT EXISTS match_player (
    game_id             INTEGER NOT NULL REFERENCES "match"(game_id) ON DELETE CASCADE,
    puuid               TEXT NOT NULL REFERENCES player(puuid),
    team                INTEGER NOT NULL,
    is_owner            INTEGER NOT NULL DEFAULT 0 CHECK (is_owner IN (0, 1)),
    champion_id         INTEGER NOT NULL,
    kills               INTEGER,
    deaths              INTEGER,
    assists             INTEGER,
    win                 INTEGER,
    spell1_id           INTEGER,
    spell2_id           INTEGER,
    perk0               INTEGER,
    perk1               INTEGER,
    perk2               INTEGER,
    perk3               INTEGER,
    perk4               INTEGER,
    perk5               INTEGER,
    perk_primary_style  INTEGER,
    perk_sub_style      INTEGER,
    stats_json          TEXT,
    PRIMARY KEY (game_id, puuid),
    CHECK (length(puuid) > 0)
);

CREATE INDEX IF NOT EXISTS idx_match_player_puuid
    ON match_player (puuid);

-- Notatka do gracza z konkretnego meczu.
CREATE TABLE IF NOT EXISTS note (
    id              INTEGER PRIMARY KEY,
    puuid           TEXT NOT NULL REFERENCES player(puuid),
    game_id         INTEGER NOT NULL REFERENCES "match"(game_id) ON DELETE CASCADE,
    text            TEXT NOT NULL,
    created_at_ms   INTEGER NOT NULL,
    updated_at_ms   INTEGER NOT NULL,
    UNIQUE (puuid, game_id)
);

CREATE INDEX IF NOT EXISTS idx_note_puuid
    ON note (puuid);
