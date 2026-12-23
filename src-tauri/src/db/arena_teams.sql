-- Arena (migracja 3): klient zna tylko dwa identyfikatory drużyn (po połowie graczy lobby), a
-- prawdziwą drużynę gracza dają jego statystyki (playerSubteamId). Mecze Areny zapisane przed
-- poprawką mają drużyny 100 i 200 — przeliczone tu z zapisanych statystyk, żeby sojusznikiem był
-- partner z pary, a nie cała połowa lobby. Mecze bez playerSubteamId zostają bez zmian.
UPDATE match_player
SET team = json_extract(stats_json, '$.playerSubteamId')
WHERE json_valid(stats_json)
  AND COALESCE(json_extract(stats_json, '$.playerSubteamId'), 0) > 0;

-- Drużyna użytkownika w meczu to drużyna jego występu.
UPDATE "match"
SET owner_team = (
    SELECT team FROM match_player
    WHERE match_player.game_id = "match".game_id AND match_player.is_owner = 1
)
WHERE (
    SELECT team FROM match_player
    WHERE match_player.game_id = "match".game_id AND match_player.is_owner = 1
) < 100;
