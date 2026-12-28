//! Tryb demo: zamiast klienta League gra scenariusz — pętla meczów na przykładowych danych.
//! Dane przechodzą przez prawdziwy rdzeń (automat stanów, supervisor, baza), więc okno
//! zachowuje się tak jak na żywo. Baza demo jest osobna od prawdziwej.
//!
//! Włączenie: zmienna `DEJAVU_QUEUE_DEMO=1` albo argument `--demo` (`npm run demo`).

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::params;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use crate::db::Db;
use crate::db::matches::upsert_full;
use crate::error::{AppError, AppResult, LcuError};
use crate::flow::source::{EventFeed, Source};
use crate::flow::state::Input;
use crate::lcu::finder::Credentials;
use crate::lcu::raw::{
    ChampSelectPlayer, ChampSelectSession, CurrentSummoner, FullMatch, GameflowGameData,
    GameflowSession, Identity, IdentityPlayer, Lobby, LobbyGameConfig, LobbyMember, MatchIndex,
    Participant, QueueInfo, Summoner, Team, TeamPlayer,
};
use crate::lcu::ws::{LcuEvent, ReconnectPolicy};
use crate::matches::{merge_full_match, skeleton_from_session};
use crate::texts::Lang;

/// Czy uruchomiono w trybie demo: zmienna `DEJAVU_QUEUE_DEMO=1` albo argument `--demo`.
pub fn enabled() -> bool {
    std::env::var_os("DEJAVU_QUEUE_DEMO").is_some_and(|value| value != "0")
        || std::env::args().any(|argument| argument == "--demo")
}

/// Osobny katalog danych trybu demo, żeby nie mieszać się z prawdziwymi danymi.
pub fn data_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join("dane-demo")
}

/// Czyści bazę demo — każdy przebieg zaczyna się od tych samych danych.
pub fn reset(data_dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(data_dir)?;
    for name in [
        crate::db::DB_FILE,
        "dejavu-queue.sqlite-wal",
        "dejavu-queue.sqlite-shm",
        "config.json",
    ] {
        let path = data_dir.join(name);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Właściciel konta w demo.
const OWNER: DemoPlayer = DemoPlayer {
    summoner_id: 1,
    name: "YourNick",
    tag: "EUW",
};

/// Gracze, z którymi „gramy” — wszyscy wymyśleni.
const POOL: [DemoPlayer; 36] = [
    player(101, "Fang", "EUW"),
    player(102, "Somebody", "123"),
    player(103, "Mirage", "WR"),
    player(104, "Xanter", "777"),
    player(105, "Lilith", "owo"),
    player(106, "Bramble", "GG"),
    player(107, "qqq", "qqq"),
    player(108, "Nadia", "NRG"),
    player(109, "Crumb", "NA1"),
    player(110, "Pike", "EUNE"),
    player(111, "Marlow", "XD"),
    player(112, "Gh0st", "GG"),
    player(113, "Acorn", "EUNE"),
    player(114, "Sapper", "GG"),
    player(115, "Kitten", "123"),
    player(116, "Peaches", "OCE"),
    player(117, "Sour", "XD"),
    player(118, "Rookie", "EUNE"),
    player(119, "OldNinja", "EZ"),
    player(120, "Verdant", "777"),
    player(121, "BlackLotus", "owo"),
    player(122, "WhiteRaven", "GG"),
    player(123, "Tide", "EUNE"),
    player(124, "Thunder", "NRG"),
    player(125, "Spark", "MVP"),
    player(126, "Rowan", "123"),
    player(127, "Meatball", "XD"),
    player(128, "Walrus", "EUNE"),
    player(129, "Zero", "1v9"),
    player(130, "Orca", "GG"),
    player(131, "Puma", "777"),
    player(132, "Lynx", "owo"),
    player(133, "Owl", "EUNE"),
    player(134, "Trapper", "ACE"),
    player(135, "Watt", "XD"),
    player(136, "Zoomer", "123"),
];

/// Kamienie szczytowe z danych gry — nazwy bierze wbudowana tabela run (`runes.rs`).
const KEYSTONES: [i64; 26] = [
    8005, 8007, 8008, 8009, 8010, 8017, 8021, 8105, 8106, 8112, 8115, 8120, 8124, 8128, 8134, 8135,
    8136, 8137, 8138, 8139, 8140, 8141, 8143, 8369, 8437, 8463,
];

/// Runy z wierszy (podrzędne) z danych gry.
const ROW_RUNES: [i64; 64] = [
    8004, 8006, 8014, 8016, 8109, 8114, 8126, 8127, 8205, 8207, 8208, 8210, 8214, 8220, 8224, 8226,
    8229, 8230, 8232, 8233, 8234, 8236, 8237, 8242, 8275, 8299, 8304, 8306, 8313, 8316, 8318, 8319,
    8320, 8321, 8339, 8344, 8345, 8347, 8351, 8352, 8359, 8360, 8401, 8410, 8414, 8415, 8416, 8429,
    8430, 8435, 8439, 8444, 8446, 8451, 8453, 8454, 8465, 8472, 8473, 9101, 9103, 9104, 9105, 9111,
];

/// Ścieżki run: Precyzja, Dominacja, Magia, Wytrzymałość, Inspiracja.
/// Identyfikator treningu w demo — spoza zakresu identyfikatorów meczów (`4_000_000_000 + …`).
const TRAINING_GAME_ID: i64 = 3_000_000_000;

const STYLES: [i64; 5] = [8000, 8100, 8200, 8300, 8400];

const CHAMPIONS: [i64; 48] = [
    1, 22, 32, 34, 42, 51, 53, 63, 64, 67, 74, 81, 84, 89, 99, 103, 105, 106, 110, 112, 114, 119,
    120, 122, 131, 136, 141, 143, 145, 147, 157, 161, 163, 164, 202, 203, 236, 238, 245, 266, 427,
    497, 498, 516, 517, 523, 526, 875,
];

const SPELLS: [i64; 8] = [3, 4, 6, 7, 11, 12, 14, 21];

const ITEMS: [i64; 47] = [
    3001, 3003, 3004, 3006, 3009, 3011, 3020, 3024, 3025, 3026, 3031, 3033, 3035, 3036, 3040, 3041,
    3042, 3043, 3044, 3046, 3047, 3050, 3053, 3057, 3065, 3066, 3068, 3071, 3072, 3074, 3075, 3077,
    3078, 3083, 3085, 3089, 3091, 3094, 3095, 3100, 3102, 3107, 3110, 3115, 3116, 3118, 3119,
];
const TRINKETS: [i64; 3] = [3340, 3363, 3364];

/// Przykładowe notatki w języku interfejsu — polskie i angielskie pod tymi samymi numerami,
/// żeby demo mogło je przemianować przy zmianie języka.
const NOTES_PL: [&str; 8] = [
    "dobry engage",
    "ten sam build co wtedy",
    "gra agresywnie w pierwszych minutach",
    "unika walk",
    "rozwozi wardy — uważaj",
    "słaby early, mocny late",
    "gankuje od poziomu 2",
    "nie przepuszcza smoka",
];

const NOTES_EN: [&str; 8] = [
    "good engage",
    "same build as last time",
    "plays aggressive early",
    "avoids fights",
    "deep wards — careful",
    "weak early, strong late",
    "ganks from level 2",
    "never skips dragon",
];

fn notes(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Pl => &NOTES_PL,
        Lang::En => &NOTES_EN,
    }
}

/// Przykładowa notatka w drugim języku, jeśli `text` jest jedną z notatek demo.
fn translated_note(lang: Lang, text: &str) -> Option<&'static str> {
    let other = match lang {
        Lang::Pl => &NOTES_EN,
        Lang::En => &NOTES_PL,
    };
    other
        .iter()
        .position(|note| *note == text)
        .map(|index| notes(lang)[index])
}
#[derive(Clone, Copy)]
struct Queue {
    id: i64,
    name: &'static str,
    map_id: i64,
}

/// Kolejki widziane u użytkownika.
const QUEUES: [Queue; 4] = [
    Queue {
        id: 450,
        name: "ARAM",
        map_id: 12,
    },
    Queue {
        id: 2400,
        name: "ARAM: Chaos",
        map_id: 12,
    },
    Queue {
        id: 420,
        name: "Rankingowa solo/duet",
        map_id: 11,
    },
    Queue {
        id: 430,
        name: "Wybór w ciemno",
        map_id: 11,
    },
];

const fn player(summoner_id: u64, name: &'static str, tag: &'static str) -> DemoPlayer {
    DemoPlayer {
        summoner_id,
        name,
        tag,
    }
}

/// Gracz demo; `puuid` powstaje z identyfikatora przywoływacza.
pub struct DemoPlayer {
    pub summoner_id: u64,
    pub name: &'static str,
    pub tag: &'static str,
}

impl DemoPlayer {
    fn puuid(&self) -> String {
        format!("demo-{}", self.summoner_id)
    }

    fn summoner(&self) -> Summoner {
        Summoner {
            puuid: self.puuid(),
            game_name: self.name.into(),
            tag_line: self.tag.into(),
        }
    }

    fn identity(&self) -> IdentityPlayer {
        IdentityPlayer {
            puuid: self.puuid(),
            game_name: self.name.into(),
            tag_line: self.tag.into(),
        }
    }
}

fn owner() -> CurrentSummoner {
    CurrentSummoner {
        puuid: OWNER.puuid(),
        game_name: OWNER.name.into(),
        tag_line: OWNER.tag.into(),
        summoner_id: OWNER.summoner_id,
    }
}

fn pool() -> &'static [DemoPlayer] {
    &POOL
}

/// Prosty powtarzalny generator — te same ziarno, ten sam przebieg.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15 | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    /// Prawda ze średnio percent procent szans.
    fn chance(&mut self, percent: u8) -> bool {
        self.below(100) < percent as usize
    }

    fn between(&mut self, low: i64, high: i64) -> i64 {
        low + self.below((high - low + 1) as usize) as i64
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// `count` różnych elementów w losowej kolejności.
    fn sample<'a, T>(&mut self, items: &'a [T], count: usize) -> Vec<&'a T> {
        let mut order: Vec<usize> = (0..items.len()).collect();
        for position in 0..count {
            let swap = position + self.below(items.len() - position);
            order.swap(position, swap);
        }
        order[..count].iter().map(|&index| &items[index]).collect()
    }
}

/// Miejsce gracza w meczu: kto, po której stronie i z jakim wynikiem.
#[derive(Clone)]
struct Seat {
    player: &'static DemoPlayer,
    team: i64,
    /// Trio w Arenie (`stats.playerSubteamId` u klienta): 1–6; 0 poza Areną.
    subteam: i64,
    champion: i64,
    kills: i64,
    deaths: i64,
    assists: i64,
    spells: (i64, i64),
    items: [i64; 7],
    perks: [i64; 6],
    styles: (i64, i64),
}

/// Zaplanowany mecz: skład, postacie i statystyki są stałe, zanim gra się zacznie.
#[derive(Clone)]
pub struct GamePlan {
    pub game_id: i64,
    pub owner_win: bool,
    queue: Queue,
    duration_s: i64,
    seats: Vec<Seat>,
}

fn plan_game(rng: &mut Rng, index: usize) -> GamePlan {
    let queue = *rng.pick(&QUEUES);
    let chosen = rng.sample(pool(), 9);
    let mut players: Vec<(&DemoPlayer, i64)> = vec![(&OWNER, 100)];
    players.extend(chosen[..4].iter().map(|&player| (player, 100)));
    players.extend(chosen[4..].iter().map(|&player| (player, 200)));

    // ARAM nie używa run.
    let plain = queue.map_id == 12;
    let seats = players
        .into_iter()
        .map(|(player, team)| seat(rng, player, team, plain))
        .collect();

    GamePlan {
        game_id: 4_000_000_000 + index as i64 * 7919 + rng.below(1000) as i64,
        owner_win: rng.chance(50),
        queue,
        duration_s: rng.between(900, 2100),
        seats,
    }
}

/// Miejsce z losowymi statystykami; `plain` — tryb bez run (ARAM, Arena).
fn seat(rng: &mut Rng, player: &'static DemoPlayer, team: i64, plain: bool) -> Seat {
    Seat {
        player,
        team,
        subteam: 0,
        champion: *rng.pick(&CHAMPIONS),
        kills: rng.between(0, 30),
        deaths: rng.between(0, 20),
        assists: rng.between(0, 28),
        spells: (*rng.pick(&SPELLS), *rng.pick(&SPELLS)),
        items: {
            let mut items: [i64; 7] = std::array::from_fn(|slot| {
                if slot == 6 {
                    *rng.pick(&TRINKETS)
                } else if slot >= 3 && rng.chance(25) {
                    0
                } else {
                    *rng.pick(&ITEMS)
                }
            });
            // Drugi rząd jak w grze: przedmioty od lewej, puste sloty na końcu.
            items[3..6].sort_by_key(|id| *id == 0);
            items
        },
        perks: if plain {
            [0; 6]
        } else {
            std::array::from_fn(|slot| *rng.pick(if slot == 0 { &KEYSTONES } else { &ROW_RUNES }))
        },
        styles: if plain {
            (0, 0)
        } else {
            let primary = rng.below(STYLES.len());
            let secondary = rng.below(STYLES.len() - 1);
            (
                STYLES[primary],
                STYLES[secondary + usize::from(secondary >= primary)],
            )
        },
    }
}

/// Kolejka Areny w demo [zgłoszenie 12, pkt 8].
const ARENA: Queue = Queue {
    id: 1700,
    name: "Arena",
    map_id: 30,
};

/// Mecz Areny [korekta 2026-12-26]: osiemnaście miejsc — sześć drużyn po trzy osoby, użytkownik
/// z dwiema osobami ze swojej trii. Po stronie klienta `playerSubteamId` (tu: `subteam`) łączy
/// graczy w trię — gracz należy do jednej trii, a wynik ma cała tria naraz; drużyna 100 to tria
/// wygrane, 200 — przegrane (po trzy tria na stronę).
fn plan_arena_game(rng: &mut Rng, index: usize) -> GamePlan {
    let chosen = rng.sample(pool(), 17);
    let owner_win = rng.chance(50);
    let owner_side = if owner_win { 100 } else { 200 };
    // Tria użytkownika jest pierwsza na liście — jak każda lista u klienta; pozostałe pięć trii
    // bierze resztę losowej piętnastki. Dwie z nich dzielą stronę z trio użytkownika.
    let mut trios: Vec<Vec<&DemoPlayer>> = vec![vec![&OWNER, chosen[0], chosen[1]]];
    trios.extend(chosen[2..].chunks(3).map(|trio| trio.to_vec()));
    let shares_owner_side: Vec<bool> = {
        let sides: Vec<usize> = (2..=6).collect();
        let joined = rng.sample(&sides, 2);
        (0..=6)
            .map(|subteam| subteam == 1 || joined.iter().any(|&&picked| picked == subteam))
            .collect()
    };
    let seats = trios
        .into_iter()
        .enumerate()
        .flat_map(|(position, trio)| {
            let subteam = position as i64 + 1;
            let side = if shares_owner_side[subteam as usize] {
                owner_side
            } else if owner_side == 100 {
                200
            } else {
                100
            };
            trio.into_iter()
                .map(|player| Seat {
                    subteam,
                    ..seat(rng, player, side, true)
                })
                .collect::<Vec<_>>()
        })
        .collect();

    GamePlan {
        game_id: 5_000_000_000 + index as i64 * 7919 + rng.below(1000) as i64,
        owner_win,
        queue: ARENA,
        duration_s: rng.between(600, 1200),
        seats,
    }
}

impl GamePlan {
    /// Sesja, w której pierwsze `picks_known` postaci jest już wybranych (reszta: `0`).
    pub fn session(&self, picks_known: usize) -> GameflowSession {
        let member = |index: usize, seat: &Seat| TeamPlayer {
            puuid: seat.player.puuid(),
            summoner_id: seat.player.summoner_id,
            champion_id: if index < picks_known {
                seat.champion
            } else {
                0
            },
        };
        let split = |team: i64| {
            self.seats
                .iter()
                .enumerate()
                .filter(|(_, seat)| seat.team == team)
                .map(|(index, seat)| member(index, seat))
                .collect()
        };
        // Arena: klient wkłada wszystkich graczy do jednej listy i nie podaje drużyn [D18].
        let arena = self.queue.id == ARENA.id;
        let everyone = || {
            self.seats
                .iter()
                .enumerate()
                .map(|(index, seat)| member(index, seat))
                .collect()
        };
        GameflowSession {
            phase: String::new(),
            game_data: GameflowGameData {
                game_id: self.game_id,
                game_mode: if arena {
                    "CHERRY".into()
                } else {
                    String::new()
                },
                queue: QueueInfo {
                    id: self.queue.id,
                    description: self.queue.name.into(),
                    map_id: self.queue.map_id,
                },
                team_one: if arena { everyone() } else { split(100) },
                team_two: if arena { Vec::new() } else { split(200) },
            },
        }
    }

    /// Pełny mecz ze statystykami, jak kończy się gra.
    pub fn full_match(&self, created_ms: i64) -> FullMatch {
        let mut participant_identities = Vec::new();
        let mut participants = Vec::new();
        // Arena: o wyniku rozstrzygają strony meczu (u klienta 100 i 0), bez względu na wynik użytkownika.
        let arena = self.queue.id == ARENA.id;
        for (index, seat) in self.seats.iter().enumerate() {
            let participant_id = index as i64 + 1;
            let won = if arena {
                seat.team == 100
            } else {
                (seat.team == 100) == self.owner_win
            };
            participant_identities.push(Identity {
                participant_id,
                player: seat.player.identity(),
            });
            participants.push(Participant {
                participant_id,
                champion_id: seat.champion,
                spell1_id: seat.spells.0,
                spell2_id: seat.spells.1,
                team_id: seat.team,
                stats: json!({
                    "kills": seat.kills,
                    "deaths": seat.deaths,
                    "assists": seat.assists,
                    "win": won,
                    "playerSubteamId": seat.subteam,
                    "item0": seat.items[0], "item1": seat.items[1], "item2": seat.items[2],
                    "item3": seat.items[3], "item4": seat.items[4], "item5": seat.items[5],
                    "item6": seat.items[6],
                    "perk0": seat.perks[0], "perk1": seat.perks[1], "perk2": seat.perks[2],
                    "perk3": seat.perks[3], "perk4": seat.perks[4], "perk5": seat.perks[5],
                    "perkPrimaryStyle": seat.styles.0,
                    "perkSubStyle": seat.styles.1,
                    "champLevel": 9 + seat.kills % 10,
                    "totalDamageDealtToChampions": seat.kills * 9_500 + seat.assists * 1_200,
                    "totalDamageTaken": seat.deaths * 6_000 + 8_000,
                    "goldEarned": 9_000 + seat.kills * 450 + seat.assists * 200,
                    "totalMinionsKilled": seat.kills * 4 + 40,
                    "neutralMinionsKilled": seat.kills,
                    "visionScore": seat.assists * 2 + 8,
                    "totalHeal": seat.assists * 350,
                    "timeCCingOthers": seat.assists * 3,
                }),
            });
        }
        // Arena jak w próbce u klienta: strony meczu to 100 (wygrana) i 0, po dziewięć graczy —
        // trii drużyn (playerSubteamId 1–6) rozkładają się między nie.
        let teams = if arena {
            vec![
                Team {
                    team_id: 100,
                    win: "Win".into(),
                },
                Team {
                    team_id: 0,
                    win: "Fail".into(),
                },
            ]
        } else {
            let (top, bottom) = if self.owner_win {
                ("Win", "Fail")
            } else {
                ("Fail", "Win")
            };
            vec![
                Team {
                    team_id: 100,
                    win: top.into(),
                },
                Team {
                    team_id: 200,
                    win: bottom.into(),
                },
            ]
        };
        FullMatch {
            game_id: self.game_id,
            participant_identities,
            participants,
            teams,
            queue_id: self.queue.id,
            map_id: self.queue.map_id,
            game_duration: self.duration_s,
            game_creation: created_ms,
            game_version: "16.24.846.9498".into(),
        }
    }
}

/// Zapisuje przeszłe mecze i notatki (co drugi mecz dostaje jedną), żeby karty od razu miały historię.
pub fn seed_history(db: &Db, seed: u64) -> AppResult<usize> {
    let mut rng = Rng::new(seed);
    let names: HashMap<String, Summoner> = pool()
        .iter()
        .map(|player| (player.puuid(), player.summoner()))
        .collect();
    let now = now_ms();
    let mut seeded = 0;

    let conn = db.lock()?;
    for index in 1..=26_usize {
        let plan = plan_game(&mut rng, index);
        // Coraz świeższe mecze, mniej więcej co dwa dni.
        let days_ago = 1 + (26 - index) as i64 * 2 + rng.below(2) as i64;
        let created_ms = now - days_ago * 86_400_000 - rng.below(40_000_000) as i64;
        let mut session = plan.session(10);
        session.phase = "InProgress".into();
        let Some(mut record) = skeleton_from_session(&session, &owner(), &names) else {
            continue;
        };
        merge_full_match(&mut record, &plan.full_match(created_ms))?;
        upsert_full(&conn, &record)?;

        if index % 2 == 0 {
            let seat = rng.pick(&plan.seats[1..]);
            conn.execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?4)
                 ON CONFLICT (puuid, game_id) DO NOTHING",
                params![
                    seat.player.puuid(),
                    record.game_id,
                    rng.pick(notes(crate::texts::lang())),
                    created_ms + 3_600_000
                ],
            )?;
        }
        seeded += 1;
    }
    drop(conn);
    Ok(seeded)
}

/// Zmienia w bazie demo przykładowe notatki na język `lang` (tylko tryb demo, po zmianie języka
/// w ustawieniach). Podaje liczbę zmienionych notatek; notatki wpisane ręcznie zostają.
pub fn relabel_notes(db: &Db, lang: Lang) -> AppResult<usize> {
    let conn = db.lock()?;
    let notes: Vec<(i64, String)> = conn
        .prepare("SELECT id, text FROM note ORDER BY id")?
        .query_map([], |row| -> rusqlite::Result<(i64, String)> {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let changes: Vec<(i64, &str)> = notes
        .iter()
        .filter_map(|(id, text)| Some((*id, translated_note(lang, text)?)))
        .collect();
    for (id, text) in &changes {
        conn.execute("UPDATE note SET text = ?2 WHERE id = ?1", params![id, text])?;
    }
    Ok(changes.len())
}

/// Nazwy postaci używanych w demo (z klienta League, 2026-12-22) — do kafelków z literą,
/// bo w demo nie ma klienta, z którego można by pobrać portrety.
const CHAMPION_NAMES: [(i64, &str); 48] = [
    (1, "Annie"),
    (22, "Ashe"),
    (32, "Amumu"),
    (34, "Anivia"),
    (42, "Corki"),
    (51, "Caitlyn"),
    (53, "Blitzcrank"),
    (63, "Brand"),
    (64, "Lee Sin"),
    (67, "Vayne"),
    (74, "Heimerdinger"),
    (81, "Ezreal"),
    (84, "Akali"),
    (89, "Leona"),
    (99, "Lux"),
    (103, "Ahri"),
    (105, "Fizz"),
    (106, "Volibear"),
    (110, "Varus"),
    (112, "Viktor"),
    (114, "Fiora"),
    (119, "Draven"),
    (120, "Hecarim"),
    (122, "Darius"),
    (131, "Diana"),
    (136, "Aurelion Sol"),
    (141, "Kayn"),
    (143, "Zyra"),
    (145, "Kai'Sa"),
    (147, "Seraphine"),
    (157, "Yasuo"),
    (161, "Vel'Koz"),
    (163, "Taliyah"),
    (164, "Camille"),
    (202, "Jhin"),
    (203, "Kindred"),
    (236, "Lucian"),
    (238, "Zed"),
    (245, "Ekko"),
    (266, "Aatrox"),
    (427, "Ivern"),
    (497, "Rakan"),
    (498, "Xayah"),
    (516, "Ornn"),
    (517, "Sylas"),
    (523, "Aphelios"),
    (526, "Rell"),
    (875, "Sett"),
];

/// Wszystkie nazwy postaci z demo: `(id, nazwa)`.
pub fn champion_names() -> impl Iterator<Item = (i64, &'static str)> {
    CHAMPION_NAMES.iter().copied()
}

/// Nazwa postaci o identyfikatorze `id`, jeśli jest w demo.
pub fn champion_name(id: i64) -> Option<&'static str> {
    CHAMPION_NAMES
        .iter()
        .find(|(champion, _)| *champion == id)
        .map(|(_, name)| *name)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

#[derive(Default)]
struct DemoState {
    phase: String,
    plan: Option<GamePlan>,
    /// Ile postaci jest już wybranych w bieżącym meczu.
    picks_known: usize,
    /// Pełne mecze dostępne już „w historii” klienta.
    matches: HashMap<i64, FullMatch>,
    /// Klient działa, ale nie odpowiada (do pokazania ekranu „klient niedostępny”).
    unreachable: bool,
    /// Trwa narzędzie treningowe: mecz poza zakresem [D17], ekran „Teraz” mówi o tym
    /// [zgłoszenie 9, pkt 2].
    training: bool,
    /// Lobby klienta w scenariuszu: identyfikatory przywoływaczy, pierwszy to użytkownik.
    lobby: Option<Lobby>,
    /// Sesja wyboru ARAM sceny `champselect-aram`; `None` poza nią.
    champ_select: Option<ChampSelectScene>,
}

/// Scenariusz demo: trzyma bieżącą fazę, sesję i gotowe mecze oraz ogłasza zmiany fazy.
pub struct Demo {
    state: Mutex<DemoState>,
    events: broadcast::Sender<LcuEvent>,
    running: Arc<AtomicBool>,
    /// Żądanie sceny: `true` — wątek cyklu ma ustąpić przy najbliższej okazji i przestać
    /// zmieniać stan, dopóki scena go nie zwolni (`cycle`).
    hold: watch::Sender<bool>,
    /// Potwierdzenie cyklu: `true` — wątek cyklu stoi i niczego nie zmienia.
    parked: watch::Sender<bool>,
}

static ACTIVE: OnceLock<Arc<Demo>> = OnceLock::new();

impl Demo {
    pub fn new() -> Arc<Self> {
        let (events, _) = broadcast::channel(64);
        // Obie flagi zaczynają na „fałsz”: cykl biegnie, scena jeszcze niczego nie trzyma.
        let (hold, _) = watch::channel(false);
        let (parked, _) = watch::channel(false);
        Arc::new(Self {
            state: Mutex::new(DemoState {
                phase: "Lobby".into(),
                ..DemoState::default()
            }),
            events,
            running: Arc::new(AtomicBool::new(true)),
            hold,
            parked,
        })
    }

    /// Tworzy scenariusz i ustawia go jako źródło danych aplikacji.
    pub fn launch() -> Arc<Self> {
        ACTIVE.get_or_init(Self::new).clone()
    }

    pub fn source(self: &Arc<Self>) -> DemoSource {
        DemoSource { demo: self.clone() }
    }

    /// Flagę czyta źródło poświadczeń supervisora: `false` = klient nie działa.
    pub fn running_flag(&self) -> Arc<AtomicBool> {
        self.running.clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LcuEvent> {
        self.events.subscribe()
    }

    pub fn set_running(&self, running: bool) {
        self.running.store(running, Ordering::Relaxed);
    }

    /// Klient działa, ale nie odpowiada na żądania — jak klient, który się zawiesił.
    pub fn set_unreachable(&self, unreachable: bool) {
        self.lock().unreachable = unreachable;
    }

    /// Zmienia fazę i ogłasza ją, jak klient League przez WebSocket.
    pub fn set_phase(&self, phase: &str) {
        self.lock().phase = phase.to_string();
        let _ = self.events.send(LcuEvent::PhaseChanged(phase.to_string()));
    }

    /// Nowy mecz w wyborze postaci: jeszcze nic nie wiadomo o postaciach.
    pub fn start_game(&self, plan: &GamePlan) {
        {
            let mut state = self.lock();
            state.plan = Some(plan.clone());
            state.picks_known = 0;
            state.matches.remove(&plan.game_id);
            state.training = false;
            state.champ_select = None;
        }
        self.set_phase("ChampSelect");
    }

    /// Narzędzie treningowe w wyborze postaci: mecz poza zakresem [D17] — ekran „Teraz” mówi,
    /// że go nie zapisuje [zgłoszenie 9, pkt 2].
    pub fn start_training(&self) {
        {
            let mut state = self.lock();
            state.training = true;
            state.champ_select = None;
        }
        self.set_phase("ChampSelect");
    }

    /// Gracz na miejscu `seat` wybrał postać.
    pub fn pick(&self, plan: &GamePlan, seat: usize) {
        let mut state = self.lock();
        if state
            .plan
            .as_ref()
            .is_some_and(|current| current.game_id == plan.game_id)
        {
            state.picks_known = (seat + 1).max(state.picks_known).min(plan.seats.len());
        }
    }

    /// Mecz jest już dostępny w historii klienta (statystyki do pobrania).
    pub fn publish_full_match(&self, plan: &GamePlan) {
        self.lock()
            .matches
            .insert(plan.game_id, plan.full_match(now_ms()));
    }

    /// Lobby w scenariuszu: `members` to identyfikatory przywoływaczy (pierwszy — użytkownik).
    /// Zmiana jest ogłaszana jak zdarzenie gniazda klienta.
    pub fn set_lobby(&self, members: &[u64]) {
        let person = |summoner_id: &u64| LobbyMember {
            puuid: format!("demo-{summoner_id}"),
            summoner_id: *summoner_id,
            // Niskie numery ikon przywoływaczy ma każdy klient (sprawdzone na żywym 2026-12-25);
            // użytkownik ma ikonę 0, żeby nie zgadzała się z pierwszym graczem demo.
            summoner_icon_id: if *summoner_id == OWNER.summoner_id {
                0
            } else {
                (*summoner_id % 100) as i64
            },
            is_bot: false,
            is_spectator: false,
        };
        let list: Vec<LobbyMember> = members.iter().map(person).collect();
        let lobby = Lobby {
            local_member: list.first().cloned().unwrap_or_default(),
            game_config: LobbyGameConfig {
                queue_id: QUEUES[0].id,
                max_lobby_size: 5,
                game_mode: "ARAM".into(),
            },
            members: list,
        };
        self.lock().lobby = Some(lobby);
        let _ = self.events.send(LcuEvent::LobbyChanged);
    }

    /// Klient opuścił lobby; bez lobby nie ma czego ogłaszać.
    pub fn set_no_lobby(&self) {
        if self.lock().lobby.take().is_some() {
            let _ = self.events.send(LcuEvent::LobbyChanged);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, DemoState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Odbiornik żądania sceny dla wątku cyklu (z [`play`]).
    fn hold_receiver(&self) -> watch::Receiver<bool> {
        self.hold.subscribe()
    }

    /// Ustawia scenę o danej nazwie: najpierw zatrzymuje cykl i czeka na jego potwierdzenie,
    /// dopiero potem nadaje stan — dzięki temu cykl nie nadpisze go po chwili. Poza nazwami
    /// z [`SCENE_NAMES`] błąd `core.error.unknownDemoScene`; `cycle` wznawia zwykły cykl.
    /// `input` to kanał wejść automatu — scena nieudanego zapisu zgłasza przez niego problem
    /// tak samo jak cykl.
    async fn scene(&self, name: &str, input: Option<&UnboundedSender<Input>>) -> AppResult<()> {
        let scene = Scene::parse(name)?;
        if scene == Scene::Cycle {
            // Wznowienie zwykłego cyklu: stan i tak od nowa ustawia pierwsza runda.
            self.hold.send_replace(false);
            return Ok(());
        }
        self.hold.send_replace(true);
        // Wątek cyklu potwierdza zatrzymanie flagą `parked`; gdy cyklu nie ma (albo właśnie
        // się kończy), nie ma kto potwierdzać — stąd limit czasu.
        if self.hold.receiver_count() > 0 {
            let mut parked = self.parked.subscribe();
            // Cykl parkuje w swoim pierwszym tyk; aplikujemy dopiero po jego potwierdzeniu.
            // Limit oczekiwania jest podzielony na próby na wypadek zawieszonego zadania cyklu —
            // po nich aplikujemy mimo to, żeby wywołanie nie wisiało w nieskończoność.
            for _ in 0..HOLD_PATIENCE_TRIES {
                if tokio::time::timeout(HOLD_PATIENCE, async {
                    while !*parked.borrow_and_update() {
                        if parked.changed().await.is_err() {
                            std::future::pending::<()>().await;
                        }
                    }
                })
                .await
                .is_ok()
                {
                    break;
                }
            }
        }
        self.apply(scene, input);
        Ok(())
    }

    /// Stan źródła ustawiony raz i trzymany. Każda scena zaczyna od czystego stanu (jak przed
    /// startem cyklu), więc kolejność scen nie ma znaczenia.
    fn apply(&self, scene: Scene, input: Option<&UnboundedSender<Input>>) {
        match scene {
            Scene::Cycle => {} // obsłużone w [`Demo::scene`]
            Scene::Lobby(count) => {
                self.reset_source();
                self.set_phase("Lobby");
                let members: Vec<u64> = std::iter::once(OWNER.summoner_id)
                    .chain(
                        pool()
                            .iter()
                            .take(count - 1)
                            .map(|player| player.summoner_id),
                    )
                    .collect();
                self.set_lobby(&members);
            }
            Scene::LobbyQueued => {
                self.reset_source();
                self.set_lobby(&[OWNER.summoner_id, 101, 102]);
                self.set_phase("Matchmaking");
            }
            Scene::LobbyFailed => {
                self.reset_source();
                self.set_lobby(&[OWNER.summoner_id, 101, 102, 103]);
                self.set_phase("ReadyCheck");
                // Ten sam mechanizm co w cyklu: problem idzie wejściem automatu, a lobby
                // zostaje widoczne ze znacznikiem błędu w linii tytułowej.
                if let Some(input) = input {
                    let failure = AppError::core_args("core.error.db", &["database is locked"]);
                    let _ = input.send(Input::Problem(failure.to_string()));
                }
            }
            Scene::ChampSelect => {
                self.reset_source();
                let plan = scene_plan(5101, 1);
                self.start_game(&plan);
                // Wybór w toku: połowa postaci wybrana, reszta jeszcze nie.
                for seat in 0..plan.seats.len() / 2 {
                    self.pick(&plan, seat);
                }
            }
            Scene::ChampSelectAram => {
                self.reset_source();
                self.lock().champ_select = Some(ChampSelectScene::new());
                self.set_phase("ChampSelect");
            }
            Scene::Game5 => {
                self.reset_source();
                let plan = scene_plan(5201, 2);
                self.start_game(&plan);
                for seat in 0..plan.seats.len() {
                    self.pick(&plan, seat);
                }
                self.set_phase("InProgress");
            }
            Scene::GameArena => {
                self.reset_source();
                let plan = scene_arena_plan(5301, 3);
                self.start_game(&plan);
                for seat in 0..plan.seats.len() {
                    self.pick(&plan, seat);
                }
                self.set_phase("InProgress");
            }
            Scene::Post5 | Scene::PostArena => {
                self.reset_source();
                let plan = match scene {
                    Scene::PostArena => scene_arena_plan(5501, 5),
                    _ => scene_plan(5401, 4),
                };
                self.start_game(&plan);
                for seat in 0..plan.seats.len() {
                    self.pick(&plan, seat);
                }
                // Statystyki gotowe od razu: ekran „Koniec gry” je pokaże, a jego zegar
                // bezczynności (30 s) działa po prawdziwie.
                self.publish_full_match(&plan);
                self.set_phase("EndOfGame");
            }
            Scene::Off => {
                self.reset_source();
                self.set_phase("Lobby");
                self.set_running(false);
            }
            Scene::Unreachable => {
                self.reset_source();
                self.set_phase("Lobby");
                self.set_unreachable(true);
            }
            Scene::Training => {
                self.reset_source();
                self.start_training();
            }
        }
    }

    /// Czysty stan źródła, jak przed startem cyklu: klient działa, bez gry, bez lobby i bez
    /// „niedostępności”. Scena dopowiada resztę.
    fn reset_source(&self) {
        {
            let mut state = self.lock();
            state.plan = None;
            state.picks_known = 0;
            state.training = false;
            state.unreachable = false;
            state.lobby = None;
            state.champ_select = None;
            state.matches.clear();
        }
        self.set_running(true);
    }
}

/// Wszystkie nazwy scen — stabilne, dokładnie te: skrypt testów i dokumentacja powołują się na nie.
pub const SCENE_NAMES: [&str; 17] = [
    "lobby1",
    "lobby2",
    "lobby3",
    "lobby4",
    "lobby5",
    "lobby-queued",
    "lobby-failed",
    "champselect",
    "champselect-aram",
    "game5",
    "game-arena",
    "post5",
    "post-arena",
    "off",
    "unreachable",
    "training",
    "cycle",
];

/// Scena trybu demo: stan źródła ustawiany od razu i trzymany, jakby klient League stan zmienił
/// i stanął w miejscu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scene {
    /// Lobby z 1–5 osobami (pierwsza — użytkownik, reszta z puli demo).
    Lobby(usize),
    /// Lobby z nakładką „Czekam w kolejce”.
    LobbyQueued,
    /// Lobby ze znacznikiem nieudanego zapisu.
    LobbyFailed,
    /// Wybór postaci w toku — część postaci wybrana, bez uniku.
    ChampSelect,
    /// Wybór postaci ARAM — sesja gameflow nie istnieje (404), skład tylko w sesji wyboru.
    ChampSelectAram,
    /// Gra pięć na pięć.
    Game5,
    /// Gra Areny — trzy osoby w sześciu drużynach.
    GameArena,
    /// „Koniec gry” po pięć na pięć, ze statystykami.
    Post5,
    /// „Koniec gry” po Arenie, ze statystykami.
    PostArena,
    /// Klient wyłączony.
    Off,
    /// Klient działa, ale nie odpowiada.
    Unreachable,
    /// Mecz poza zakresem — narzędzie treningowe (kolejka 4000).
    Training,
    /// Wznowienie zwykłego cyklu od początku.
    Cycle,
}

impl Scene {
    fn parse(name: &str) -> AppResult<Self> {
        let scene = if let Some(count) = name
            .strip_prefix("lobby")
            .and_then(|count| count.parse::<usize>().ok())
            .filter(|count| (1..=5).contains(count))
        {
            Self::Lobby(count)
        } else {
            match name {
                "lobby-queued" => Self::LobbyQueued,
                "lobby-failed" => Self::LobbyFailed,
                "champselect" => Self::ChampSelect,
                "champselect-aram" => Self::ChampSelectAram,
                "game5" => Self::Game5,
                "game-arena" => Self::GameArena,
                "post5" => Self::Post5,
                "post-arena" => Self::PostArena,
                "off" => Self::Off,
                "unreachable" => Self::Unreachable,
                "training" => Self::Training,
                "cycle" => Self::Cycle,
                _ => return Err(AppError::core_args("core.error.unknownDemoScene", &[name])),
            }
        };
        Ok(scene)
    }
}

/// Ile czekać na potwierdzenie zatrzymania cyklu: zwykle dochodzi od razu; limit jest na
/// wypadek właśnie kończącego się wątku cyklu (testy grają skończoną liczbę meczów).
const HOLD_PATIENCE: Duration = Duration::from_millis(100);
/// Ile prób oczekiwania na parkowanie cyklu, zanim scena aplikuje mimo wszystko.
const HOLD_PATIENCE_TRIES: u32 = 20;

/// Czekanie na żądanie sceny (flaga `hold`) — do użycia w `select` obok snu cyklu.
async fn wait_for_hold(receive: &mut watch::Receiver<bool>) {
    while !*receive.borrow_and_update() {
        if receive.changed().await.is_err() {
            // Nadawca ginie razem z demem: koniec dema kończy i ten wątek.
            std::future::pending::<()>().await;
        }
    }
}

/// Czekanie na koniec trzymania (`cycle`).
async fn wait_for_release(receive: &mut watch::Receiver<bool>) {
    while *receive.borrow_and_update() {
        if receive.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Tyknięcie scenariusza albo ustąpienie scenie: scena przerywa sen od razu (bez aktywnego
/// oczekiwania i bez dzielenia snu), potwierdza zatrzymanie flagą `parked` i czeka na `cycle`.
/// Zwraca `true`, gdy cykl ma zacząć się od nowa.
async fn tick(demo: &Demo, hold: &mut watch::Receiver<bool>, base: Duration, ticks: u32) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(base * ticks) => false,
        _ = wait_for_hold(hold) => {
            demo.parked.send_replace(true);
            wait_for_release(hold).await;
            demo.parked.send_replace(false);
            true
        }
    }
}

/// Plan meczu sceny: stałe ziarno — scena wygląda jednakowo przy każdym użyciu (do porównania
/// zrzutów), a indeks robi z identyfikatorów gry różne sceny.
fn scene_plan(seed: u64, index: usize) -> GamePlan {
    plan_game(&mut Rng::new(seed), index)
}

/// Plan meczu Areny dla sceny — jak [`scene_plan`].
fn scene_arena_plan(seed: u64, index: usize) -> GamePlan {
    plan_arena_game(&mut Rng::new(seed), index)
}

/// Postacie sceny `champselect-aram` — z tabeli demo, żeby miały nazwy i portrety.
const ARAM_PICKS: [i64; 5] = [22, 51, 99, 42, 145];

/// Sesja wyboru ARAM trzymana w scenie `champselect-aram`: pierwszy odczyt to wybór
/// początkowy, kolejne — po zamianie postaci, żeby ekran „Teraz” się odświeżył.
struct ChampSelectScene {
    initial: ChampSelectSession,
    swapped: ChampSelectSession,
    reads: u32,
}

impl ChampSelectScene {
    fn new() -> Self {
        Self {
            initial: aram_champ_select(false),
            swapped: aram_champ_select(true),
            reads: 0,
        }
    }

    fn read(&mut self) -> ChampSelectSession {
        let session = if self.reads == 0 {
            &self.initial
        } else {
            &self.swapped
        };
        self.reads = self.reads.saturating_add(1);
        session.clone()
    }
}

/// Sesja wyboru ARAM jak u klienta: komórki 0–4 w obu drużynach (te same numery po obu
/// stronach), lokalny gracz — właściciel konta — w komórce 3 sojuszników, puuidy zaciemnione
/// i różne od konta, identyfikatory przywoływaczy z puli demo (program pozna z nich nazwy).
/// `swapped` — po zamianie postaci lokalnego gracza z pierwszym sojusznikiem.
fn aram_champ_select(swapped: bool) -> ChampSelectSession {
    let mut picks = ARAM_PICKS;
    if swapped {
        picks.swap(0, 3);
    }
    let people = pool();
    let my_players = [&people[0], &people[1], &people[2], &OWNER, &people[3]];
    let their_players = [&people[4], &people[5], &people[6], &people[7], &people[8]];
    let my_team = (0..5)
        .map(|cell| ChampSelectPlayer {
            cell_id: cell,
            summoner_id: my_players[cell as usize].summoner_id,
            puuid: format!("obf-my-{cell}"),
            champion_id: picks[cell as usize],
        })
        .collect();
    let their_team = (0..5)
        .map(|cell| ChampSelectPlayer {
            cell_id: cell,
            summoner_id: their_players[cell as usize].summoner_id,
            puuid: format!("obf-their-{cell}"),
            champion_id: 0,
        })
        .collect();
    ChampSelectSession {
        local_player_cell_id: Some(3),
        my_team,
        their_team,
    }
}

/// Scena trybu demo po nazwie dla działającego programu: uchwyt dema bierze z jego uruchomienia;
/// bez niego (poza trybem demo) błąd jak dla innych poleceń demo.
pub async fn run_scene(name: &str, input: Option<&UnboundedSender<Input>>) -> AppResult<()> {
    scene_for(ACTIVE.get(), name, input).await
}

/// Jak [`run_scene`], ale uchwyt dema podany jawnie — testy podają `None` albo własne demo.
async fn scene_for(
    active: Option<&Arc<Demo>>,
    name: &str,
    input: Option<&UnboundedSender<Input>>,
) -> AppResult<()> {
    let demo = active.ok_or_else(|| AppError::core_invalid("core.error.demoNotLaunched"))?;
    demo.scene(name, input).await
}

/// Odgrywa `games` meczów (0 = bez końca) w tempie `base` (jeden „tyk” scenariusza).
/// `input` to kanał wejść automatu — scenariusz zgłasza przez niego błąd zapisu.
/// Każde tyknięcie może ustąpić scenie ([`Demo::scene`]): wtedy cykl przestaje prowadzić stan,
/// a po `cycle` zaczyna się od nowa.
pub async fn play(
    demo: Arc<Demo>,
    base: Duration,
    games: usize,
    seed: u64,
    input: Option<UnboundedSender<Input>>,
) {
    let mut rng = Rng::new(seed);
    let mut hold = demo.hold_receiver();

    let mut index = 0;
    'cycle: while games == 0 || index < games {
        index += 1;
        // Mecz w wyborze postaci, z którego ktoś unika [zgłoszenie 6, pkt 16]: karty pojawiają się
        // i znikają, szkielet nie zostaje w bazie, a „Teraz” wraca do ekranu stanu. (Plan liczony
        // zawsze; stan dostaje go tylko bez żądania sceny — patrz niżej.)
        let dodged = plan_game(&mut rng, 5000 + index);
        // Czysty start rundy (także po powrocie ze sceny przez `cycle`): klient działa, bez
        // lobby, spoczynek w lobby — jak na starcie dema. Każdy stan trwa dłużej niż tyk
        // supervisora, bo ten zauważa klienta dopiero przy swoim tyknięciu [zgłoszenie 6, pkt 18].
        // Scena może jednak czekać już przed pierwszą rundą (`--demo-scene` przy starcie) albo
        // tuż po wznowieniu: czyszczenie nadpisałoby jej stan, zanim cykl zdąży zaparkować na
        // pierwszym tyk — dlatego tylko bez żądania sceny.
        if !*hold.borrow_and_update() {
            demo.set_unreachable(false);
            demo.set_running(true);
            demo.set_no_lobby();
            demo.set_phase("Lobby");
            demo.start_game(&dodged);
        }
        for seat in 0..3 {
            if tick(&demo, &mut hold, base, 1).await {
                continue 'cycle;
            }
            demo.pick(&dodged, seat);
        }
        if tick(&demo, &mut hold, base, 4).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        if tick(&demo, &mut hold, base, 8).await {
            continue 'cycle;
        }
        demo.set_running(false);
        if tick(&demo, &mut hold, base, 10).await {
            continue 'cycle;
        }
        demo.set_running(true);
        demo.set_unreachable(true);
        if tick(&demo, &mut hold, base, 10).await {
            continue 'cycle;
        }
        demo.set_unreachable(false);
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }

        // Lobby przed grą [spec 2026-12-25, zgłoszenie 16 pkt 2]: użytkownik z dwoma osobami, po
        // chwili dołącza trzecia, a potem czwarta — lobby pełne, pięć osób. Dalej szukanie gry
        // i sprawdzenie gotowości — lobby z rozmyciem i napisem „Czekam w kolejce”. W wyborze
        // postaci lobby już nie ma. Błąd zapisu przychodzi po lobby, w sprawdzeniu gotowości:
        // od zgłoszenia 12 nie zasłania lobby — widać rząd kart z rozmyciem i znacznik błędu
        // w linii tytułowej, a znika on przy następnym udanym zapisie (tutaj — szkieletu meczu).
        demo.set_phase("Lobby");
        demo.set_lobby(&[1, 101, 102]);
        if tick(&demo, &mut hold, base, 8).await {
            continue 'cycle;
        }
        demo.set_lobby(&[1, 101, 102, 103]);
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }
        demo.set_lobby(&[1, 101, 102, 103, 104]);
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }
        demo.set_phase("Matchmaking");
        if tick(&demo, &mut hold, base, 8).await {
            continue 'cycle;
        }
        demo.set_phase("ReadyCheck");
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }
        if let Some(input) = &input {
            let failure = AppError::core_args("core.error.db", &["database is locked"]);
            let _ = input.send(Input::Problem(failure.to_string()));
        }
        if tick(&demo, &mut hold, base, 8).await {
            continue 'cycle;
        }

        let plan = plan_game(&mut rng, 1000 + index);
        demo.set_no_lobby();

        demo.start_game(&plan);
        for seat in 0..plan.seats.len() {
            if tick(&demo, &mut hold, base, 1).await {
                continue 'cycle;
            }
            demo.pick(&plan, seat);
        }
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }

        demo.set_phase("GameStart");
        if tick(&demo, &mut hold, base, 1).await {
            continue 'cycle;
        }
        demo.set_phase("InProgress");
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }

        // Klient znika w trakcie meczu [zgłoszenie 9, pkt 15]: gdy go nie ma od dwóch tyknięć,
        // karty ustępują ekranowi „Klient League nie jest uruchomiony”, a gdy wraca w tej samej
        // grze — wracają. Program zauważa brak klienta najpóźniej po swoim tyknięciu (5 s) i czeka
        // jeszcze 10 s, więc klient musi być nieobecny dłużej, żeby ekran było widać.
        demo.set_running(false);
        if tick(&demo, &mut hold, base, 22).await {
            continue 'cycle;
        }
        demo.set_running(true);
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }

        demo.set_phase("WaitingForStats");
        if tick(&demo, &mut hold, base, 2).await {
            continue 'cycle;
        }
        demo.set_phase("EndOfGame");
        if tick(&demo, &mut hold, base, 4).await {
            continue 'cycle;
        }
        demo.publish_full_match(&plan);

        // „Koniec gry” zostaje do powrotu do lobby albo wejścia do kolejki [D20, zgłoszenie 9,
        // pkt 9; zgłoszenie 22]: po meczu klient najpierw wraca do lobby z drugą osobą (to kończy
        // „Koniec gry” od razu — ekran lobby), a potem szuka gry (nakładka kolejki).
        if tick(&demo, &mut hold, base, 16).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        demo.set_lobby(&[1, 104]);
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }
        demo.set_phase("Matchmaking");
        if tick(&demo, &mut hold, base, 6).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        if tick(&demo, &mut hold, base, 2).await {
            continue 'cycle;
        }
        demo.set_no_lobby();

        // Narzędzie treningowe poza zakresem [D17, zgłoszenie 9, pkt 2]: ekran „Teraz” mówi, że go
        // nie zapisuje, zamiast czekać na grę.
        demo.start_training();
        if tick(&demo, &mut hold, base, 5).await {
            continue 'cycle;
        }
        demo.set_phase("InProgress");
        if tick(&demo, &mut hold, base, 4).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }

        // Koniec meczu, którego program nie widział [zgłoszenie 9, pkt 13]: klient znika na czas
        // całej gry (restart, awaria) i wraca dopiero na ekranie po meczu. Program czyta wtedy
        // fazę i sesję — mecz, który nigdy nie był bieżący, dostaje ekran „Koniec gry” ze statystykami.
        demo.set_running(false);
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }
        let unseen = plan_game(&mut rng, 2000 + index);
        demo.start_game(&unseen);
        if tick(&demo, &mut hold, base, 2).await {
            continue 'cycle;
        }
        demo.set_phase("InProgress");
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }
        demo.set_phase("EndOfGame");
        demo.publish_full_match(&unseen);
        demo.set_running(true);
        // Ten „Koniec gry” zostaje sam dłużej niż 30 s bezczynności [zgłoszenie 9, pkt 8]:
        // statystyki przychodzą po ok. 5 s i od nich liczy się zegar, więc ekran sam ustępuje
        // „Teraz” po ok. 35–40 s. Kliknięcie pola notatki albo wpisywanie go podtrzymuje.
        if tick(&demo, &mut hold, base, 44).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        if tick(&demo, &mut hold, base, 4).await {
            continue 'cycle;
        }

        // Mecz Areny [zgłoszenie 12, pkt 8, korekta 2026-12-26]: w trakcie meczu klient nie dzieli
        // graczy na drużyny, więc „Teraz” pokazuje wszystkie osiemnaście kart w dwóch kolumnach po
        // kolei; po meczu obie osoby z trii użytkownika są wśród sojuszników na „Koniec gry”.
        let arena = plan_arena_game(&mut rng, 3000 + index);
        demo.start_game(&arena);
        for seat in 0..arena.seats.len() {
            if tick(&demo, &mut hold, base, 1).await {
                continue 'cycle;
            }
            demo.pick(&arena, seat);
        }
        if tick(&demo, &mut hold, base, 4).await {
            continue 'cycle;
        }
        demo.set_phase("GameStart");
        if tick(&demo, &mut hold, base, 1).await {
            continue 'cycle;
        }
        demo.set_phase("InProgress");
        if tick(&demo, &mut hold, base, 8).await {
            continue 'cycle;
        }
        demo.set_phase("WaitingForStats");
        if tick(&demo, &mut hold, base, 2).await {
            continue 'cycle;
        }
        demo.set_phase("EndOfGame");
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }
        demo.publish_full_match(&arena);
        if tick(&demo, &mut hold, base, 12).await {
            continue 'cycle;
        }
        demo.set_phase("Lobby");
        if tick(&demo, &mut hold, base, 3).await {
            continue 'cycle;
        }
    }
}

/// Sesja narzędzia treningowego jak u klienta: sam użytkownik na pierwszej liście, tryb gry
/// `PRACTICETOOL`, kolejka 4000 — mecz poza zakresem [D17].
fn training_session(phase: &str) -> GameflowSession {
    let owner = owner();
    GameflowSession {
        phase: phase.to_string(),
        game_data: GameflowGameData {
            game_id: TRAINING_GAME_ID,
            game_mode: "PRACTICETOOL".into(),
            queue: QueueInfo {
                id: 4000,
                description: "Narzędzie treningowe".into(),
                map_id: 11,
            },
            team_one: vec![TeamPlayer {
                puuid: owner.puuid,
                summoner_id: owner.summoner_id,
                champion_id: 0,
            }],
            team_two: Vec::new(),
        },
    }
}

/// Źródło danych dla supervisora w trybie demo.
#[derive(Clone)]
pub struct DemoSource {
    demo: Arc<Demo>,
}

impl DemoSource {
    /// Klient „wyłączony” (flaga `running`) albo „nieodpowiadający” (`unreachable`) nie odpowiada
    /// na żądania — jak prawdziwy klient, zanim program zauważy jego brak. Błąd połączenia: tylko
    /// taki supervisor uznaje za „klient niedostępny”.
    fn answering(&self) -> AppResult<()> {
        let running = self.demo.running.load(Ordering::Relaxed);
        let unreachable = self.demo.lock().unreachable;
        if running && !unreachable {
            return Ok(());
        }
        Err(AppError::Lcu(LcuError::Transport(
            "connection refused (demo)".into(),
        )))
    }
}

struct DemoFeed {
    receiver: broadcast::Receiver<LcuEvent>,
}

impl EventFeed for DemoFeed {
    fn next_event(&mut self) -> Pin<Box<dyn Future<Output = Option<LcuEvent>> + Send + '_>> {
        Box::pin(async move { self.receiver.recv().await.ok() })
    }
}

impl Source for DemoSource {
    async fn open(
        _creds: &Credentials,
        _reconnect: ReconnectPolicy,
        want_events: bool,
    ) -> AppResult<(Self, Option<Box<dyn EventFeed>>)> {
        let demo = ACTIVE
            .get()
            .map(Arc::clone)
            .ok_or_else(|| AppError::core_invalid("core.error.demoNotLaunched"))?;
        let feed = want_events.then(|| {
            Box::new(DemoFeed {
                receiver: demo.subscribe(),
            }) as Box<dyn EventFeed>
        });
        Ok((Self { demo }, feed))
    }

    fn for_background(&self) -> AppResult<Self> {
        Ok(self.clone())
    }

    async fn phase(&self) -> AppResult<String> {
        self.answering()?;
        Ok(self.demo.lock().phase.clone())
    }

    /// Jak u klienta: bez gry (faza `None`) nie ma sesji.
    async fn session(&self) -> AppResult<GameflowSession> {
        self.answering()?;
        let state = self.demo.lock();
        if state.training {
            return Ok(training_session(&state.phase));
        }
        let plan = state
            .plan
            .as_ref()
            .filter(|_| state.phase != "None")
            .ok_or(LcuError::NotFound)?;
        let mut session = plan.session(state.picks_known);
        session.phase = state.phase.clone();
        Ok(session)
    }

    /// Jak u klienta: bez lobby endpoint odpowiada 404.
    async fn lobby(&self) -> AppResult<Lobby> {
        self.answering()?;
        self.demo
            .lock()
            .lobby
            .clone()
            .ok_or(LcuError::NotFound.into())
    }

    async fn current_summoner(&self) -> AppResult<CurrentSummoner> {
        Ok(owner())
    }

    async fn summoner(&self, summoner_id: u64) -> AppResult<Summoner> {
        std::iter::once(&OWNER)
            .chain(pool())
            .find(|player| player.summoner_id == summoner_id)
            .map(DemoPlayer::summoner)
            .ok_or(LcuError::NotFound.into())
    }

    /// Mecz jest dostępny dopiero po zakończeniu gry.
    async fn full_match(&self, game_id: i64) -> AppResult<FullMatch> {
        self.demo
            .lock()
            .matches
            .get(&game_id)
            .cloned()
            .ok_or_else(|| LcuError::NotFound.into())
    }

    /// Historia trybu demo jest gotowa od startu — nie ma czego importować.
    async fn match_index(&self, _beg: u32, _end: u32) -> AppResult<MatchIndex> {
        Ok(MatchIndex::default())
    }

    /// Demo prowadzi wybór postaci przez sesję gameflow (scena `champselect`); w scenie
    /// `champselect-aram` sesji gameflow nie ma (404), a skład jest w sesji wyboru — pierwszy
    /// odczyt to wybór początkowy, kolejny po zamianie postaci.
    async fn champ_select(&self) -> AppResult<Option<ChampSelectSession>> {
        self.answering()?;
        let mut state = self.demo.lock();
        Ok(state.champ_select.as_mut().map(ChampSelectScene::read))
    }

    /// Kolejki widziane w demo — nazwa trybu dla ekranu lobby.
    async fn queues(&self) -> AppResult<Vec<QueueInfo>> {
        Ok(QUEUES
            .iter()
            .map(|queue| QueueInfo {
                id: queue.id,
                description: queue.name.into(),
                map_id: queue.map_id,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matches::{merge_full_match, skeleton_from_session};

    fn names() -> HashMap<String, Summoner> {
        pool()
            .iter()
            .map(|player| (player.puuid(), player.summoner()))
            .collect()
    }

    #[test]
    fn planned_game_is_a_recorded_match_with_ten_humans() {
        let mut rng = Rng::new(7);
        let plan = plan_game(&mut rng, 1);

        let session = plan.session(10);
        let mut record =
            skeleton_from_session(&session, &owner(), &names()).expect("mecz do zapisu");
        assert_eq!(record.players.len(), 10);
        assert!(!record.stats_fetched);

        merge_full_match(&mut record, &plan.full_match(1_000)).unwrap();

        assert!(record.stats_fetched);
        assert_eq!(record.owner_win, Some(plan.owner_win));
        assert_eq!(record.players.len(), 10);
        assert!(record.players.iter().all(|player| player.kills.is_some()));
        assert!(record.players.iter().any(|player| player.perks.is_some()));
    }

    /// [zgłoszenie 12, pkt 8, korekta 2026-12-26] Mecz Areny w demo wygląda jak u klienta: Arena to
    /// trzy osoby w sześciu drużynach — w sesji wszyscy gracze (osiemnastu) w jednej liście i tryb
    /// `CHERRY` (ekran „Teraz” ułoży ich w dwóch kolumnach po kolei), w pełnym meczu trię łączy
    /// `playerSubteamId`, a `teamId` i `teams` są jak w próbce Areny — po meczu obie osoby z trii
    /// użytkownika są sojusznikami z wynikiem swojej drużyny.
    #[test]
    fn an_arena_game_looks_like_the_client() {
        use std::collections::{HashMap, HashSet};

        let mut rng = Rng::new(11);
        let plan = plan_arena_game(&mut rng, 3001);

        assert_eq!(plan.seats.len(), 18);
        let session = plan.session(18);
        assert!(crate::matches::is_arena(&session));
        assert_eq!(session.game_data.game_mode, "CHERRY");
        assert_eq!(session.game_data.queue.id, 1700);
        assert_eq!(session.game_data.team_one.len(), 18);
        assert!(session.game_data.team_two.is_empty());
        assert_eq!(session.game_data.team_one[0].puuid, OWNER.puuid());
        let mut record =
            skeleton_from_session(&session, &owner(), &HashMap::new()).expect("mecz do zapisu");
        assert_eq!(record.queue_id, 1700);
        // W trakcie meczu klient nie zna trii: sam użytkownik wśród sojuszników.
        assert_eq!(
            record
                .players
                .iter()
                .filter(|player| record.is_ally(player))
                .count(),
            1
        );

        let full = plan.full_match(1_000);
        assert_eq!(full.participants.len(), 18);
        let subteam = |index: usize| full.participants[index].stats["playerSubteamId"].as_i64();
        // Trio użytkownika: trzy gracze o tym samym `playerSubteamId` na początku listy.
        assert_eq!(subteam(0), Some(1));
        assert_eq!(subteam(1), Some(1), "osoba z trii użytkownika");
        assert_eq!(subteam(2), Some(1), "osoba z trii użytkownika");
        assert!(subteam(3).is_some_and(|id| id > 1));
        // Sześć trii, po trzy osoby w każdej — gracz należy do jednej trii.
        let subteams: HashSet<i64> = full
            .participants
            .iter()
            .map(|participant| participant.stats["playerSubteamId"].as_i64().unwrap())
            .collect();
        assert_eq!(subteams.len(), 6);
        for trio in 1..=6_i64 {
            let members = full
                .participants
                .iter()
                .filter(|participant| participant.stats["playerSubteamId"].as_i64() == Some(trio))
                .count();
            assert_eq!(members, 3, "tria {trio}");
        }
        for (index, participant) in full.participants.iter().enumerate() {
            let won = participant.stats["win"].as_bool().expect("wynik");
            assert_eq!(won, participant.team_id == 100, "uczestnik {index}");
        }
        let places = full
            .teams
            .iter()
            .map(|team| (team.team_id, team.win.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            places,
            vec![(100, "Win".to_string()), (0, "Fail".to_string())]
        );
        // Zwycięstwo użytkownika zgadza się z planem meczu — i cała jego tria dzieli wynik.
        assert_eq!(
            full.participants[0].stats["win"].as_bool(),
            Some(plan.owner_win)
        );
        assert_eq!(
            full.participants[1].stats["win"].as_bool(),
            Some(plan.owner_win)
        );
        assert_eq!(
            full.participants[2].stats["win"].as_bool(),
            Some(plan.owner_win)
        );

        // Po meczu: obie osoby z trii są sojusznikami użytkownika, pozostali — przeciwnikami.
        merge_full_match(&mut record, &full).unwrap();
        assert_eq!(
            record
                .players
                .iter()
                .filter(|player| record.is_ally(player))
                .count(),
            3
        );
        assert_eq!(record.owner_win, Some(plan.owner_win));
    }

    #[test]
    fn planned_game_keeps_empty_item_slots_at_the_end_of_the_second_row() {
        let mut rng = Rng::new(11);
        let mut with_empty = 0;
        for index in 0..500 {
            for seat in &plan_game(&mut rng, index).seats {
                let items = seat.items;
                assert!(
                    items[..3].iter().all(|id| *id != 0),
                    "pierwszy rząd pełny: {items:?}"
                );
                assert_ne!(items[6], 0, "przedmiot dodatkowy zawsze jest: {items:?}");
                // Pusty slot (0) w drugim rzędzie nie może mieć z prawej strony przedmiotu.
                assert!(
                    !items[3..6]
                        .windows(2)
                        .any(|pair| pair[0] == 0 && pair[1] != 0),
                    "pusty slot tylko na końcu rzędu: {items:?}"
                );
                if items[3..6].contains(&0) {
                    with_empty += 1;
                }
            }
        }
        // Puste sloty nadal się trafiają — reguła nie zniknęła przez przypadek.
        assert!(with_empty > 0);
    }

    #[test]
    fn demo_runes_and_styles_are_the_real_ones() {
        for id in KEYSTONES.into_iter().chain(ROW_RUNES) {
            assert!(
                crate::runes::bundled_name(crate::texts::Lang::Pl, id).is_some()
                    && crate::runes::bundled_name(crate::texts::Lang::En, id).is_some(),
                "runa {id} nie ma nazwy"
            );
        }
        assert_eq!(STYLES, [8000, 8100, 8200, 8300, 8400]);
    }

    #[test]
    fn later_games_use_different_rosters() {
        let mut rng = Rng::new(2);
        let first = plan_game(&mut rng, 1);
        let second = plan_game(&mut rng, 2);
        assert_ne!(first.game_id, second.game_id);
        let rosters = |plan: &GamePlan| {
            let session = plan.session(10);
            let mut puuids: Vec<String> = session
                .game_data
                .team_one
                .iter()
                .chain(&session.game_data.team_two)
                .map(|member| member.puuid.clone())
                .collect();
            puuids.sort();
            puuids
        };
        assert_ne!(rosters(&first), rosters(&second));
    }

    #[tokio::test]
    async fn demo_source_answers_like_the_client() {
        let demo = Demo::new();
        let source = demo.source();

        demo.set_phase("Lobby");
        assert_eq!(source.phase().await.unwrap(), "Lobby");
        // Przed pierwszą grą nie ma sesji ani meczów — jak w kliencie.
        assert!(matches!(
            source.session().await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
        assert!(matches!(
            source.full_match(5).await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
        assert_eq!(
            source.current_summoner().await.unwrap().puuid,
            owner().puuid
        );
        let known = &pool()[0];
        assert_eq!(
            source.summoner(known.summoner_id).await.unwrap().game_name,
            known.name
        );
        assert!(source.summoner(999_999).await.is_err());

        let mut rng = Rng::new(3);
        let plan = plan_game(&mut rng, 5);
        demo.start_game(&plan);
        assert_eq!(source.phase().await.unwrap(), "ChampSelect");
        let session = source.session().await.unwrap();
        assert_eq!(session.game_data.game_id, plan.game_id);
        assert!(
            session
                .game_data
                .team_one
                .iter()
                .chain(&session.game_data.team_two)
                .all(|member| member.champion_id == 0)
        );

        demo.pick(&plan, 0);
        let session = source.session().await.unwrap();
        assert_ne!(session.game_data.team_one[0].champion_id, 0);
        assert!(matches!(
            source.full_match(plan.game_id).await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));

        demo.set_phase("EndOfGame");
        demo.publish_full_match(&plan);
        assert_eq!(
            source.full_match(plan.game_id).await.unwrap().game_id,
            plan.game_id
        );
    }

    #[test]
    fn seeded_history_gives_players_a_past() {
        let db = crate::db::open_in_memory().unwrap();

        let seeded = seed_history(&db, 11).unwrap();

        assert!(seeded >= 20);
        let conn = db.lock().unwrap();
        let with_past = pool()
            .iter()
            .filter(|player| {
                crate::db::summary::summary(&conn, &owner().puuid, &player.puuid())
                    .unwrap()
                    .matches
                    > 0
            })
            .count();
        assert!(with_past >= 15, "gracze z historią: {with_past}");
        let notes: u32 = conn
            .query_row("SELECT count(*) FROM note", [], |row| row.get(0))
            .unwrap();
        assert!(notes >= 5);
    }

    #[tokio::test]
    async fn unreachable_client_reports_a_transport_error() {
        let demo = Demo::new();
        demo.set_unreachable(true);
        let error = demo.source().phase().await.unwrap_err();
        assert!(
            matches!(error, AppError::Lcu(LcuError::Transport(_))),
            "błąd: {error}"
        );
        demo.set_unreachable(false);
        assert_eq!(demo.source().phase().await.unwrap(), "Lobby");
    }

    #[tokio::test]
    async fn a_switched_off_client_stops_answering_phase_and_session() {
        // Klient „wyłączony” w demo ma zachowywać się jak wyłączony: nie odpowiada na fazę ani
        // na sesję, dopóki program go nie zauważy. Inaczej w wolnym rytmie okna demo program
        // czytałby sesję meczu rozegranego bez niego (znalezione w oknie demo 2026-12-24).
        let demo = Demo::new();
        let source = demo.source();
        demo.set_phase("Lobby");
        assert_eq!(source.phase().await.unwrap(), "Lobby");

        demo.set_running(false);

        for answer in [
            source.phase().await.map(|_| ()),
            source.session().await.map(|_| ()),
            source.lobby().await.map(|_| ()),
        ] {
            assert!(
                matches!(answer, Err(AppError::Lcu(LcuError::Transport(_)))),
                "{answer:?}"
            );
        }

        demo.set_running(true);
        assert_eq!(source.phase().await.unwrap(), "Lobby");
    }

    #[tokio::test]
    async fn a_lobby_can_be_set_and_cleared() {
        let demo = Demo::new();
        let source = demo.source();
        assert_eq!(source.lobby().await.unwrap_err().kind(), "lcu-not-found");

        demo.set_lobby(&[1, 101, 102]);
        let lobby = source.lobby().await.unwrap();
        assert_eq!(lobby.members.len(), 3);
        assert_eq!(lobby.local_member.puuid, OWNER.puuid());

        demo.set_no_lobby();
        assert_eq!(source.lobby().await.unwrap_err().kind(), "lcu-not-found");
    }

    #[tokio::test]
    async fn scenario_plays_whole_games_and_announces_phases() {
        let demo = Demo::new();
        let mut feed = demo.subscribe();
        let player = demo.clone();
        tokio::spawn(async move {
            play(player, Duration::from_millis(2), 2, 42, None).await;
        });

        let mut phases = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while phases.iter().filter(|phase| *phase == "EndOfGame").count() < 2
            && tokio::time::Instant::now() < deadline
        {
            if let Ok(LcuEvent::PhaseChanged(phase)) = feed.recv().await {
                phases.push(phase);
            }
        }

        for expected in [
            "Lobby",
            "ChampSelect",
            "GameStart",
            "InProgress",
            "WaitingForStats",
            "EndOfGame",
        ] {
            assert!(
                phases.contains(&expected.to_string()),
                "brak fazy {expected}: {phases:?}"
            );
        }
    }

    #[test]
    fn sample_names_are_english_like() {
        let polish = |text: &str| text.chars().any(|c| "ąćęłńóśźż".contains(c));
        assert!(!polish(OWNER.name) && !polish(OWNER.tag));
        for player in &POOL {
            assert!(
                !polish(player.name) && !polish(player.tag),
                "{}#{}",
                player.name,
                player.tag
            );
        }
    }

    #[test]
    fn sample_notes_follow_the_interface_language() {
        let db = crate::db::open_in_memory().unwrap();
        seed_history(&db, 7).unwrap();
        conn_of(&db)
            .execute(
                "INSERT INTO note (puuid, game_id, text, created_at_ms, updated_at_ms)
                 SELECT puuid, (SELECT min(game_id) FROM \"match\"), 'moja notatka', 1, 1
                 FROM player LIMIT 1
                 ON CONFLICT (puuid, game_id) DO NOTHING",
                [],
            )
            .unwrap();
        let texts = |list: &[&str]| -> usize {
            let conn = conn_of(&db);
            let mut rows = conn.prepare("SELECT text FROM note").unwrap();
            rows.query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .map(|text| text.unwrap())
                .inspect(|text| {
                    assert!(
                        list.contains(&text.as_str()) || text == "moja notatka",
                        "{text}"
                    )
                })
                .count()
        };
        assert!(texts(&NOTES_PL) >= 5);
        assert_eq!(relabel_notes(&db, Lang::En).unwrap(), texts(&NOTES_EN) - 1);
        assert_eq!(relabel_notes(&db, Lang::Pl).unwrap(), texts(&NOTES_PL) - 1);
    }

    fn conn_of(db: &Db) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
        db.lock().unwrap()
    }

    #[test]
    fn demo_data_lives_in_its_own_folder() {
        assert!(data_dir(Path::new("C:/dq")).ends_with("dane-demo"));
    }
}

#[cfg(test)]
mod scene_tests {
    use super::*;
    use crate::matches::outside_of;
    use crate::texts::Lang;

    /// Krótki tyk scenariusza w testach — cykl biegnie szybko, żeby wyłapać brak trzymania stanu.
    const TEST_BASE: Duration = Duration::from_millis(5);

    fn fresh() -> (Arc<Demo>, DemoSource) {
        let demo = Demo::new();
        let source = demo.source();
        (demo, source)
    }

    /// Czeka, aż warunek się spełni, z limitem czasu — dowód, że nic się nie zawiesiło.
    async fn until<F, Fut>(deadline_ms: u64, mut condition: F)
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        let deadline = tokio::time::Instant::now() + Duration::from_millis(deadline_ms);
        while !condition().await {
            assert!(
                tokio::time::Instant::now() < deadline,
                "warunek nie zdążył się spełnić"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[test]
    fn scene_names_are_exactly_the_stable_list() {
        assert_eq!(
            SCENE_NAMES,
            [
                "lobby1",
                "lobby2",
                "lobby3",
                "lobby4",
                "lobby5",
                "lobby-queued",
                "lobby-failed",
                "champselect",
                "champselect-aram",
                "game5",
                "game-arena",
                "post5",
                "post-arena",
                "off",
                "unreachable",
                "training",
                "cycle",
            ]
        );
    }

    #[tokio::test]
    async fn lobby_scenes_hold_one_to_five_people() {
        for count in 1..=5_usize {
            let (demo, source) = fresh();

            demo.scene(&format!("lobby{count}"), None).await.unwrap();

            assert_eq!(source.phase().await.unwrap(), "Lobby", "lobby{count}");
            let lobby = source.lobby().await.unwrap();
            assert_eq!(lobby.members.len(), count, "lobby{count}");
            assert_eq!(lobby.members[0].puuid, OWNER.puuid(), "lobby{count}");
            for (member, player) in lobby.members[1..].iter().zip(pool()) {
                assert_eq!(member.puuid, player.puuid(), "lobby{count}");
            }
            // Lobby bez gry: sesji nie ma, a klient odpowiada.
            assert!(
                matches!(
                    source.session().await,
                    Err(AppError::Lcu(LcuError::NotFound))
                ),
                "lobby{count}"
            );
        }
    }

    #[tokio::test]
    async fn lobby_queued_holds_the_waiting_in_queue_state() {
        let (demo, source) = fresh();

        demo.scene("lobby-queued", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "Matchmaking");
        assert_eq!(source.lobby().await.unwrap().members.len(), 3);
    }

    #[tokio::test]
    async fn lobby_failed_holds_the_failed_save_state() {
        let (demo, source) = fresh();
        let (sender, mut received) = tokio::sync::mpsc::unbounded_channel::<Input>();

        demo.scene("lobby-failed", Some(&sender)).await.unwrap();

        // Ten sam mechanizm co w cyklu: problem idzie wejściem automatu, lobby zostaje widoczne.
        let sent = tokio::time::timeout(Duration::from_secs(1), received.recv()).await;
        assert!(
            matches!(&sent, Ok(Some(Input::Problem(text))) if text.contains("database is locked")),
            "{sent:?}"
        );
        assert_eq!(source.phase().await.unwrap(), "ReadyCheck");
        assert_eq!(source.lobby().await.unwrap().members.len(), 4);
    }

    #[tokio::test]
    async fn champselect_holds_a_pick_with_some_champions_taken() {
        let (demo, source) = fresh();

        demo.scene("champselect", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "ChampSelect");
        let session = source.session().await.unwrap();
        let everyone: Vec<_> = session
            .game_data
            .team_one
            .iter()
            .chain(&session.game_data.team_two)
            .collect();
        assert_eq!(everyone.len(), 10);
        let picked = everyone
            .iter()
            .filter(|member| member.champion_id != 0)
            .count();
        assert!(picked > 0 && picked < everyone.len(), "wybrano: {picked}");
        // Trwa wybór, nie unik: meczu w historii jeszcze nie ma.
        assert!(matches!(
            source.full_match(session.game_data.game_id).await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
        // Lobby w wyborze postaci już nie ma.
        assert!(matches!(
            source.lobby().await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
    }

    #[tokio::test]
    async fn champselect_aram_holds_an_aram_pick_without_a_gameflow_session() {
        use std::collections::HashSet;

        let (demo, source) = fresh();

        demo.scene("champselect-aram", None).await.unwrap();

        // Faza wyboru jak w ARAMie, a sesji gameflow nie ma — klient odpowiada 404.
        assert_eq!(source.phase().await.unwrap(), "ChampSelect");
        assert!(matches!(
            source.session().await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
        assert!(matches!(
            source.lobby().await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
        let session = source
            .champ_select()
            .await
            .unwrap()
            .expect("sesja wyboru ARAM");
        assert_eq!(session.my_team.len(), 5);
        assert_eq!(session.their_team.len(), 5);
        // Komórki 0–4 w obu drużynach — te same numery po obu stronach.
        let cells = |team: &[ChampSelectPlayer]| -> Vec<i64> {
            let mut cells: Vec<i64> = team.iter().map(|player| player.cell_id).collect();
            cells.sort();
            cells
        };
        assert_eq!(cells(&session.my_team), [0, 1, 2, 3, 4]);
        assert_eq!(cells(&session.their_team), [0, 1, 2, 3, 4]);
        // Lokalny gracz wskazany komórką w swojej drużynie to właściciel konta — karta „Ja”.
        let local = session
            .my_team
            .iter()
            .find(|player| Some(player.cell_id) == session.local_player_cell_id)
            .expect("lokalny gracz w myTeam");
        assert_eq!(local.summoner_id, OWNER.summoner_id);
        // Sojusznicy mają różne niezerowe postacie, przeciwnicy jeszcze bez postaci.
        let picks: HashSet<i64> = session.my_team.iter().map(|p| p.champion_id).collect();
        assert_eq!(picks.len(), 5);
        assert!(picks.iter().all(|id| *id != 0));
        assert!(session.their_team.iter().all(|p| p.champion_id == 0));
        // Puuidy wyglądają na zaciemnione, a identyfikatory przywoływaczy demo zna z nazw.
        for player in session.my_team.iter().chain(&session.their_team) {
            assert!(player.puuid.starts_with("obf-"), "{}", player.puuid);
            assert_ne!(player.puuid, OWNER.puuid());
            let summoner = source.summoner(player.summoner_id).await.unwrap();
            assert!(!summoner.game_name.is_empty());
        }
        // Zamiana postaci: kolejny odczyt różni się od pierwszego (ekran się odświeży).
        let swapped = source
            .champ_select()
            .await
            .unwrap()
            .expect("sesja po zamianie");
        let local_champion = |session: &ChampSelectSession| {
            session
                .my_team
                .iter()
                .find(|player| Some(player.cell_id) == session.local_player_cell_id)
                .map(|player| player.champion_id)
        };
        assert_ne!(local_champion(&session), local_champion(&swapped));
        assert!(
            local_champion(&swapped).is_some_and(|id| id != 0),
            "po zamianie lokalny gracz ma postać"
        );
    }

    #[tokio::test]
    async fn game5_holds_a_five_on_five_game() {
        let (demo, source) = fresh();

        demo.scene("game5", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "InProgress");
        let session = source.session().await.unwrap();
        assert!(!crate::matches::is_arena(&session));
        assert_eq!(session.game_data.team_one.len(), 5);
        assert_eq!(session.game_data.team_two.len(), 5);
        let everyone: Vec<_> = session
            .game_data
            .team_one
            .iter()
            .chain(&session.game_data.team_two)
            .collect();
        assert!(everyone.iter().all(|member| member.champion_id != 0));
        // Gra w toku: statystyk jeszcze nie ma.
        assert!(matches!(
            source.full_match(session.game_data.game_id).await,
            Err(AppError::Lcu(LcuError::NotFound))
        ));
    }

    #[tokio::test]
    async fn game_arena_holds_an_eighteen_seat_arena_game() {
        let (demo, source) = fresh();

        demo.scene("game-arena", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "InProgress");
        let session = source.session().await.unwrap();
        assert!(crate::matches::is_arena(&session));
        assert_eq!(session.game_data.queue.id, 1700);
        assert_eq!(session.game_data.game_mode, "CHERRY");
        // Korekta 2026-12-26: Arena to trzy osoby w sześciu drużynach — osiemnaście miejsc.
        assert_eq!(session.game_data.team_one.len(), 18);
        assert!(session.game_data.team_two.is_empty());
    }

    #[tokio::test]
    async fn post5_holds_end_of_game_with_full_stats() {
        let (demo, source) = fresh();

        demo.scene("post5", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "EndOfGame");
        let session = source.session().await.unwrap();
        assert!(!crate::matches::is_arena(&session));
        let full = source.full_match(session.game_data.game_id).await.unwrap();
        assert_eq!(full.participants.len(), 10);
        assert!(full.participants.iter().all(|p| p.stats["kills"].is_i64()));
    }

    #[tokio::test]
    async fn post_arena_holds_end_of_game_with_the_owner_trio() {
        let (demo, source) = fresh();

        demo.scene("post-arena", None).await.unwrap();

        assert_eq!(source.phase().await.unwrap(), "EndOfGame");
        let session = source.session().await.unwrap();
        assert!(crate::matches::is_arena(&session));
        let full = source.full_match(session.game_data.game_id).await.unwrap();
        assert_eq!(full.participants.len(), 18);
        // Trio użytkownika: obie osoby ze swojej trii mają ten sam `playerSubteamId`.
        assert_eq!(full.participants[0].stats["playerSubteamId"], 1);
        assert_eq!(full.participants[1].stats["playerSubteamId"], 1);
        assert_eq!(full.participants[2].stats["playerSubteamId"], 1);
    }

    #[tokio::test]
    async fn off_holds_a_switched_off_client() {
        let (demo, source) = fresh();

        demo.scene("off", None).await.unwrap();

        assert!(!demo.running_flag().load(Ordering::Relaxed));
        for answer in [
            source.phase().await.map(|_| ()),
            source.session().await.map(|_| ()),
            source.lobby().await.map(|_| ()),
        ] {
            assert!(
                matches!(answer, Err(AppError::Lcu(LcuError::Transport(_)))),
                "{answer:?}"
            );
        }
    }

    #[tokio::test]
    async fn unreachable_holds_an_unreachable_client() {
        let (demo, source) = fresh();

        demo.scene("unreachable", None).await.unwrap();

        // Klient działa (flaga na true), ale nie odpowiada — jak klient, który się zawiesił.
        assert!(demo.running_flag().load(Ordering::Relaxed));
        assert!(matches!(
            source.phase().await,
            Err(AppError::Lcu(LcuError::Transport(_)))
        ));
    }

    #[tokio::test]
    async fn training_holds_a_match_the_core_leaves_out_of_scope() {
        let (demo, source) = fresh();

        demo.scene("training", None).await.unwrap();

        let session = source.session().await.unwrap();
        // Kolejka 4000 z trybem `PRACTICETOOL` — ta sama kwalifikacja treningu co w rdzeniu.
        assert_eq!(session.game_data.queue.id, 4000);
        assert_eq!(session.game_data.game_mode, "PRACTICETOOL");
        assert_eq!(
            outside_of(&session),
            Some(crate::matches::Outside::Training)
        );
    }

    #[tokio::test]
    async fn a_scene_requested_before_the_cycle_starts_is_not_overwritten() {
        let (demo, source) = fresh();

        // Scena bez żywego cyklu: aplikuje od razu, nie ma komu potwierdzać parkowania.
        demo.scene("off", None).await.unwrap();
        // Cykl startuje PO scenie (jak `--demo-scene` przy starcie programu): czyszczenie
        // pierwszej rundy nie może nadpisać jej stanu, zanim cykl zaparkuje.
        let player = demo.clone();
        let cycle = tokio::spawn(async move {
            play(player, TEST_BASE, 0, 42, None).await;
        });
        // Kilka tyknięć cyklu ma czas zejść.
        tokio::time::sleep(TEST_BASE * 8).await;

        // Scena „off”: klient wyłączony — źródło dalej nie odpowiada.
        assert!(
            source.phase().await.is_err(),
            "czyszczenie rundy nadpisało scenę: klient znowu „działa”"
        );
        // Po wznowieniu cykl rusza normalnie od czystego stanu (pierwszy unik).
        demo.scene("cycle", None).await.unwrap();
        until(2_000, || async {
            matches!(source.phase().await.as_deref(), Ok("ChampSelect"))
        })
        .await;
        cycle.abort();
    }

    #[tokio::test]
    async fn an_unknown_scene_name_is_an_error_in_both_languages() {
        let (demo, _) = fresh();

        for name in ["nope", "lobby6", "lobby0", "GAME5", ""] {
            let error = demo.scene(name, None).await.unwrap_err();
            assert_eq!(
                error.user_message(Lang::Pl),
                format!("nieznana scena dema: {name}"),
                "{name}"
            );
            assert_eq!(
                error.user_message(Lang::En),
                format!("unknown demo scene: {name}"),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn scenes_without_the_demo_launched_report_it_like_other_demo_commands() {
        let error = scene_for(None, "game5", None).await.unwrap_err();

        // Ten sam błąd co źródło demo poza uruchomionym demem (kategoria „Nieprawidłowe dane”).
        assert_eq!(
            error.user_message(Lang::Pl),
            "Nieprawidłowe dane: tryb demo nie został uruchomiony"
        );
        assert_eq!(
            error.user_message(Lang::En),
            "Invalid data: demo mode was not launched"
        );
    }

    #[tokio::test]
    async fn a_scene_holds_the_source_still_while_the_cycle_stands_down() {
        let (demo, source) = fresh();
        let player = demo.clone();
        tokio::spawn(async move {
            play(player, TEST_BASE, 0, 42, None).await;
        });
        // Cykl zdąży ruszyć (pierwszy unik w wyborze postaci), zanim scena go zatrzyma.
        until(2_000, || async {
            matches!(source.phase().await.as_deref(), Ok("ChampSelect"))
        })
        .await;

        demo.scene("game5", None).await.unwrap();

        // Trzymanie: stan sceny zostaje bez zmian, choć cykl dalej „tyka”.
        let held = source.session().await.unwrap();
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let session = source.session().await.unwrap();
            assert_eq!(session.game_data.game_id, held.game_data.game_id);
            assert_eq!(source.phase().await.unwrap(), "InProgress");
        }
    }

    #[tokio::test]
    async fn cycle_resumes_the_ordinary_cycle_from_the_beginning() {
        let (demo, source) = fresh();
        let player = demo.clone();
        tokio::spawn(async move {
            play(player, TEST_BASE, 0, 42, None).await;
        });
        // Cykl zdąży ruszyć (pierwszy unik w wyborze postaci), zanim scena go zatrzyma.
        until(2_000, || async {
            matches!(source.phase().await.as_deref(), Ok("ChampSelect"))
        })
        .await;

        demo.scene("off", None).await.unwrap();
        // Klient wyłączony trzyma: brak odpowiedzi także po chwili.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(matches!(
            source.phase().await,
            Err(AppError::Lcu(LcuError::Transport(_)))
        ));

        demo.scene("cycle", None).await.unwrap();
        // Cykl wraca do początku: klient znów odpowiada i faza wraca do zwykłego przebiegu.
        until(2_000, || async {
            matches!(
                source.phase().await.as_deref(),
                Ok("Lobby") | Ok("ChampSelect")
            )
        })
        .await;
    }

    #[tokio::test]
    async fn every_scene_in_a_row_completes_without_a_deadlock() {
        let (demo, source) = fresh();
        let (sender, _received) = tokio::sync::mpsc::unbounded_channel::<Input>();
        let player = demo.clone();
        tokio::spawn(async move {
            play(player, TEST_BASE, 0, 42, None).await;
        });
        // Cykl zdąży ruszyć (pierwszy unik w wyborze postaci), zanim sceny zaczną go zatrzymywać.
        until(2_000, || async {
            matches!(source.phase().await.as_deref(), Ok("ChampSelect"))
        })
        .await;

        // Cała lista po kolei, niech żadna nie zablokuje reszty; na koniec zwykły cykl wraca.
        let whole = tokio::time::timeout(Duration::from_secs(10), async {
            for name in SCENE_NAMES {
                demo.scene(name, Some(&sender))
                    .await
                    .unwrap_or_else(|error| panic!("scena {name}: {error}"));
            }
        })
        .await;
        assert!(whole.is_ok(), "sceny bez zakleszczenia");

        demo.scene("cycle", None).await.unwrap();
        until(2_000, || async { source.phase().await.is_ok() }).await;
    }
}
