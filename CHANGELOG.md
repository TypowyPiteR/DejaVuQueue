# Changelog

Notable changes to Déjà Queue. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
versions follow [Semantic Versioning](https://semver.org/), and every release has a page with
downloads on [GitHub Releases](https://github.com/TypowyPiteR/DejaVuQueue/releases). Installed
copies check GitHub for a newer release and install it only after verifying the package signature.

## [Unreleased]

### Added

- Portable data mode: a `dane` folder next to the program that contains the database or
  `config.json` takes precedence over the folder chosen in the settings.
- Orphaned player rows are cleaned up, keeping players who have a match or a note.
- A security policy, code of conduct, changelog, issue templates and a pull request template;
  Dependabot alerts enabled and the `windows` crate kept on Tauri's 0.62 line.

### Changed

- With "Show the app window when a game is detected" off, the end-of-game screen no longer
  replaces an open History; closing History shows it then.
- Unused inventory slots are moved to the end of the item rows, like in the League client;
  summoner spells are shown in round frames like runes.
- After the event socket reconnects the app reads the game phase at once; the WebSocket handshake
  timeout is part of the reconnect policy (still 5 s).

## [0.2.5] — 2026-12-30

### Changed

- An ARAM pick keeps its identifier while the client session is being read — a slow read no longer
  starts a second one before the previous result has been passed on, so the cards no longer shift.
- The app follows the League client phases and the end of a game more closely: the first event
  WebSocket is retried in the background with the reason logged, reconnecting is cancel-safe, the
  end of the event stream no longer looks like the client leaving, `PreEndOfGame` is treated as the
  end-of-game phase, repeated phase and `Delete` events are ignored, player names are fetched in the
  background with a retry limit, and pick and roster refreshes keep separate counters.
- When the event socket goes silent, the phase is asked at most once per tick.

### Fixed

- "Delete all data" no longer lets a late session read or a late phase event write a skeleton back
  after the reset.
- A started game that ends in idle, Replay or Watching is cleared and does not come back without a new game signal.
- Review fixes across the interface, the core (reconnect handling, safe imports, backup and data
  handling), the tests and the release scripts.

## [0.2.4] — 2026-12-28

### Added

- The app says why it cannot start (a message box) instead of closing silently.

### Changed

- Update progress and errors stay visible after leaving Settings.
- The Postgame screen leaves at once when the client returns to the lobby.

### Fixed

- Unsaved note text is kept when saving fails, and Restart waits until it is saved.
- Reset stops the setup import and stale reads; note drafts survive opening Settings; a failed
  update can be retried.

## [0.2.3] — 2026-12-26

### Changed

- Today's shared games show as "previous game" or "2–3 games ago" (up to three games back);
  older games today show the hour, earlier days show how long ago. The game in progress is not
  counted in History.
- An ARAM: Chaos pick shows the team before the client assigns champions.

### Fixed

- The ARAM mode is taken only from a non-empty lobby; review fixes to the History and tests.

## [0.2.2] — 2026-12-26

### Changed

- An ARAM pick shows the team also right after a finished game, and you are always in your own
  team; the local player of an ARAM pick never appears without a champion.
- A failed champion-select session read is retried and logged with its real reason; the waiting
  screen is there from the first moment after start; the lobby fits a free window.
- A failed action in the settings shows an error, and the program opens even when its language
  cannot be applied.

### Fixed

- A pick that ends without a game leaves no cards, and leftovers of such picks are removed at
  start.

## [0.2.1] — 2026-12-26

### Fixed

- An ARAM pick shows the team from the champion-select session; a dodged ARAM pick gets a fresh
  team on the next pick.
- A lone lobby card has the full card height; the status screen is there at start even without the
  client.

## Earlier releases

0.2.0, 0.1.0 and earlier: see [GitHub Releases](https://github.com/TypowyPiteR/DejaVuQueue/releases).
