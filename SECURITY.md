# Security policy

Déjà Queue is a local Windows app: it only reads the local API of the League client, keeps its
data on your computer, never sends player data anywhere and installs updates signed with the
project key.

## Supported versions

Only the newest release of the 0.2.x line receives fixes. Older versions get no security updates —
update through the app or download the newest zip from
[Releases](https://github.com/TypowyPiteR/DejaVuQueue/releases).

## Reporting a vulnerability

Report it privately through **Security → Report a vulnerability** in this repository
([new advisory](https://github.com/TypowyPiteR/DejaVuQueue/security/advisories/new)). Do not open
a public issue, pull request or discussion for a vulnerability.

A useful report says what is affected (version of the app, Windows version), how to reproduce it
and what the impact could be. Please give the maintainer time to answer and fix it before saying
anything publicly.

## What counts

- The app itself — the interface (`src/`) and the core (`src-tauri/`).
- Handling of the League client's local API, credentials and the data folder (the database, the
  diagnostic log, backups, the ZIP backup).
- The update path — update checks, the signature of the update package and the replacement of the
  program.
- The release pipeline and the workflows in `.github/`.

A problem in League of Legends, in the League client or on Riot's side is not ours — report it to
Riot Games.

## What to expect

- There is no bug bounty and no reward for reports.
- There is no separate security e-mail address: the only channel is GitHub Security in this
  repository. Please do not send reports by other means.

Thank you for reporting privately.
