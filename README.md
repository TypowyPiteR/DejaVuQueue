# Déjà Queue

A local Windows app that shows **who you play League of Legends with**. When a game starts it lists
your teammates and opponents and whether you have met them before — when, in which mode, with what
result and K/D/A. After the game you can leave a note on every player, and in **History** you search
players and browse the matches you share, with the details of each one (items, summoner spells,
runes, stats).

Everything stays on your computer. The app only reads the local API of the League client (read-only),
does not use the official Riot API, never sends player data anywhere and has no telemetry. The only
outgoing traffic is GitHub, for update checks.

![The Game screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-game.png)

*The screenshots show the newest release with sample data from the demo mode. Each
[release](https://github.com/TypowyPiteR/DejaVuQueue/releases) page keeps the screenshots of its
version.*

## What it does

- **Lobby.** When the League client is in a lobby, the screen lists the people in it side by side, one
  tall card each, the summoner icon on top: the matches you share, your win–loss balance, the last
  encounter and your notes; hover a card for the shared matches. While the client is searching for a
  match the cards stay, blurred, with "Waiting in the queue" in the middle. When champion select
  starts, the match cards take their place. If a save fails meanwhile, the lobby stays and a small
  alert mark by the queue name carries the message.

  ![The Lobby screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-lobby.png)
- **Game.** When a game is found, the screen lists allies and enemies with champion portraits, the
  number of matches you share, your win–loss balance against them and the last encounter; hover a
  card for the shared matches and your notes. In Arena, where the client does not name the teams
  during the game, the screen lists everyone in two columns, you first. The window does not jump in
  front of the game: only its taskbar button flashes, and if you are in History or in the settings you
  stay there. If you prefer the window to come forward on its own and switch to the game, there is a
  setting for it.

  ![The Arena screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-arena.png)
- **Postgame.** After the game the screen stays until the next one — or until you open History, go
  back to the lobby, enter the queue, close the League client for about ten seconds, or let thirty
  seconds pass without touching a note. That time starts anew when the statistics of the game arrive, when you open a
  note field or type in it, and when you come back from the settings; while a note field is open it
  does not run. A dashed box on every card opens the note field; Enter saves and moves on, Esc
  discards. Text you have not saved is kept when the screen changes.

  ![The Postgame screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-postgame.png)

- **History.** Search players, open a player's page (champions, balance, average K/D/A, notes) and
  expand any shared match to see the build, spells, runes and stats of that game.

  ![The History screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-history.png)

- **Title bar.** The tabs Game / History / Settings sit in the middle; on the right there is
  **Restart** (the circular arrow), which saves unsaved note text and restarts the app, and the
  window buttons.
- **Window size.** Like the League client, the window comes in three fixed sizes — 1344×840,
  1792×1120 and 2688×1680, one for each screen class (Full HD, WQHD, 4K UHD) — and the interface
  scales with the size, so the screen looks the same at all of them. The smallest is the smallest
  window in which the game and postgame screens fit without scrollbars. By default it takes the
  size for the monitor; the others can be chosen in the settings. On a screen where none fits,
  the window keeps a free size as before.
- **Tray.** The close button hides the window to the tray (the app keeps running and detecting
  games); the tray menu has Open, History, Settings and Quit. Started with Windows, the app waits in
  the tray — autostart can be turned off in the settings.
- **Settings** (the gear in the title bar): launch at startup, automatic update checks, bringing the
  window forward when a game is found, interface language, window size, the data folder, a backup to
  one ZIP file and deleting all data.

  ![The Settings screen](https://github.com/TypowyPiteR/DejaVuQueue/releases/latest/download/screenshot-settings.png)

## Download and run

1. Download `DejaVuQueue_<version>_x64.zip` from [Releases](https://github.com/TypowyPiteR/DejaVuQueue/releases)
   and unpack it anywhere.
2. Run `dejavu-queue.exe`. There is no installer.

At the first start the app asks where to keep its data (by default the `dane` folder next to the
program) and, in the background, imports your 20 most recent matches.

- **SmartScreen.** The program is not digitally signed, so Windows shows "Windows protected your
  computer" at the first start: choose **More info → Run anyway**. The warning is only for files
  downloaded by a browser; a version installed by the updater does not trigger it.
- **WebView2.** The interface is drawn by Microsoft Edge WebView2, which Windows 11 has. Without it
  the app does not start and shows a message instead; install the free
  [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
- **League of Legends.** The client has to be running and logged in.

## Where the data lives

In the folder chosen at the first start (by default `dane` next to the program):

- `dejavu-queue.sqlite` — matches, players and notes;
- `config.json` — settings;
- `ikony/` — portraits and icons fetched from the League client (a cache);
- `dejavu-queue.log` — a small diagnostic log (see below).

The folder can be changed later in the settings (the app moves the data), and everything can be
saved to one ZIP file and loaded on another computer. Settings → "Delete all data" clears the
database, the icons and the settings. The folder may be synchronized by a cloud service, but do not
run the app on two computers at once on the same folder — the database with the notes can get
corrupted.

A `dane` folder next to the program that contains app data (the database or `config.json`) takes
precedence over a folder chosen in the settings, so copying the program folder together with
`dane` carries the data to another computer. An empty `dane` folder — for example one left behind
after the data was moved — does not override the chosen folder.

The diagnostic log records the app's own steps with times in UTC: when it connected to the League
client, which game phases it saw, what it saved, what failed. It never contains player names,
account names, match ids or the client's credentials, it stays out of the ZIP backup, and it is
capped at 1 MB (the previous file is kept as `dejavu-queue.1.log`). It is there to find out why
something was missed — the end of a game, for instance — so attach it when reporting such a problem.

## Interface languages

Polish and English. The app follows the language of Windows and can be switched in the settings.
Short mode names ("Solo/Duo", "Flex", "Blind Pick", "Chaos", "URF") and the names of runes come with
the app; every other name comes from the League client.

## Updates

At start and then every six hours the app checks whether the newest release on GitHub is newer than
itself and marks it with a gold dot next to the gear. Installing is up to you: the package is
verified against a key built into the app before the program is replaced and restarted. The data
folder is not touched; a failed update leaves the working version as it is. Notable changes are
listed in [CHANGELOG.md](CHANGELOG.md).

## Good to know

- The app uses the unofficial local API of the League client, read-only. I consider the risk that
  Riot counts this as a rule violation low, but it cannot be guaranteed.
- Riot Games asks products that use the League client API to register in the Riot Developer
  Portal, even when they need no API key. Déjà Queue is registered there; it does not use a Riot
  API key and sends nothing to Riot.
- In ranked champion select the client hides the opposing team until the game starts; the "Enemies"
  column fills in during the loading screen.
- The history import only sees what the League client has loaded at the moment: at first the client
  offers only the most recent matches; older ones are imported at later starts, as the client loads
  them.
- In an Aram pick the client hides the players' real ids, so the allies' shared-match counters stay
  empty during the pick; the opponents' champions appear when the game starts.

## Build from source

You need Node.js 24 or newer with npm, Rust (the MSVC toolchain) and the Visual Studio Build Tools
with the C++ workload.

```powershell
npm install
npm run demo                                 # demo mode: a scripted game instead of the League client
npm run tauri dev                            # development run against the real client
npm test                                     # interface tests (Vitest)
cargo test --manifest-path src-tauri/Cargo.toml   # core tests
npm run check                                # type check and translation check
npx tauri build --no-bundle                  # the program: src-tauri/target/release/dejavu-queue.exe
```

The demo mode (`npm run demo`) plays the whole loop on sample data in a separate `dane-demo` folder —
for looking at the screens without playing. Each cycle shows the idle screens (client off, client
unreachable, a failed save), a dodged champion select, a lobby with "Waiting in the queue" over it
and a full game. Without the League client the
demo has no game icons; the release screenshots are made from the built program by
`scripts/release-shots.mjs`, which adds the icons of the demo data first. To steer the demo window
yourself (for checks or screenshots), start the built program with `dejavu-queue.exe --demo
--demo-debug-port=9222` (any port from 1024 to 65535; the demo then keeps its own browser profile,
so it can run next to the real app) and use the [Chrome DevTools Protocol](https://chromedevtools.github.io/devtools-protocol/)
on `http://127.0.0.1:9222/json`; outside the demo mode the port argument does nothing.

## Project layout

- `src/` — the interface (React, TypeScript): the Game, Postgame, History and Settings screens;
  `src/i18n/` holds the Polish and English texts.
- `src-tauri/src/` — the core (Rust): the League client connection (`lcu/`), the game state machine
  (`flow/`), the SQLite database (`db/`), the history import (`sync/mod.rs`), the ZIP backup
  (`backup.rs`), updates (`update.rs`), the tray (`tray.rs`), the demo mode (`demo/`).
- `src-tauri/tests/` — integration tests of the core with anonymised samples of client responses.

## Contributing

Pull requests are welcome from forks: one change per branch, CI green, and the maintainer reviews
and squash-merges. The screenshots are made from the built program at every release, so there is
nothing to update by hand when the interface changes. The rules and the commands are in
[CONTRIBUTING.md](CONTRIBUTING.md).

## Security

The app only reads the local League client, keeps everything on your computer and installs
updates signed with the project key. If you find a weakness, report it privately through
**Security → Report a vulnerability** in this repository, not in a public issue.

## Licence

[MIT](LICENSE)

## Disclaimer

Déjà Queue is not endorsed by Riot Games and does not reflect the views or opinions of Riot Games or
anyone officially involved in producing or managing League of Legends. League of Legends and Riot
Games are trademarks or registered trademarks of Riot Games, Inc.
