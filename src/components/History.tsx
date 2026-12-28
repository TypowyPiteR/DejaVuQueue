// Ekran „Historia”: wyszukiwarka graczy, lista graczy i strona wybranego gracza —
// podsumowanie, wspólne mecze rozwijane po kliknięciu i notatki do poszczególnych meczów.
// Enter zapisuje notatkę, Esc porzuca; gdy strona gracza ma zniknąć, niezapisany tekst jest zapisywany [D20].

import { Fragment, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { KeyboardEvent, ReactNode } from "react";
import { api } from "../api";
import { message } from "../lib/errors";
import {
  formatDuration,
  formatEncounter,
  formatKda,
  formatMatches,
  formatNotes,
  formatPlayers,
  formatWhen,
} from "../lib/format";
import type { MatchDraft } from "../lib/notes";
import { playerName } from "../lib/players";
import { decimal } from "../lib/stats";
import type { NoteRecord, PlayerListRow, PlayerMatch, PlayerPage } from "../types";
import { MatchDetail } from "./MatchDetail";
import { Chip, relationChip, resultChip } from "./ui/Chip";
import { IconCheck, IconChevron, IconEdit, IconSearch, IconTrash } from "./ui/Icons";
import { IconButton } from "./ui/IconButton";
import { Portrait } from "./ui/Portrait";

/** Ilu graczy pokazuje lista naraz. */
const PAGE = 60;
/** Czas od ostatniego znaku do wyszukania. */
const SEARCH_DELAY_MS = 150;

type SaveNote = (puuid: string, gameId: number, text: string) => Promise<NoteRecord>;
type DeleteNote = (puuid: string, gameId: number) => Promise<boolean>;

/** Miejsce potrzebne dymkowi pod elementem: wysokość dymka z odstępem. */
const TIP_SPACE = 34;

export function History({
  saveNote,
  deleteNote,
  onDraftsChange,
  currentGameId,
}: {
  saveNote: SaveNote;
  deleteNote: DeleteNote;
  /** Zgłasza niezapisany tekst notatek — nadrzędny widok zapisuje go, zanim ekran zniknie [D20]. */
  onDraftsChange?: (drafts: MatchDraft[]) => void;
  /** Mecz trwający (wybór, start, gra): jego wiersz ma godzinę, nie „poprzedni mecz”
   *  [zgłoszenie 21, recenzja]. */
  currentGameId?: number | null;
}) {
  const [query, setQuery] = useState("");
  const [searched, setSearched] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const [rows, setRows] = useState<PlayerListRow[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const { t } = useTranslation();
  const drafts = useRef<MatchDraft[]>([]);
  const reportUp = useRef(onDraftsChange);
  reportUp.current = onDraftsChange;

  // Wyszukiwanie startuje dopiero po chwili bez pisania.
  useEffect(() => {
    const timer = setTimeout(() => setSearched(query), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [query]);

  // Jednego znaku wyszukiwarka nie przyjmuje — lista prosi o drugi.
  const short = searched.trim().length === 1;

  useEffect(() => {
    if (short) {
      setRows([]);
      return;
    }
    let alive = true;
    api
      .searchPlayers(searched, limit)
      .then((loaded) => {
        if (alive) setRows(loaded);
      })
      .catch(() => {
        if (alive) setRows([]);
      });
    return () => {
      alive = false;
    };
  }, [searched, limit, short]);

  const report = (current: MatchDraft[]) => {
    drafts.current = current;
    reportUp.current?.(current);
  };

  const select = (puuid: string) => {
    if (puuid === selected) return;
    // Niezapisany tekst notatki na stronie, która znika, jest zapisywany [D20].
    drafts.current
      .filter((note) => note.text.trim() !== "")
      .forEach((note) => {
        void saveNote(note.puuid, note.gameId, note.text).catch(() => null);
      });
    report([]);
    setSelected(puuid);
  };

  // Pierwszy gracz listy ma od razu swoją stronę; gracz, którego nie ma już na liście
  // (np. po wyszukaniu), ustępuje pierwszemu z listy — przez `select`, żeby niezapisany tekst
  // znikającej strony został zapisany [recenzja pełna].
  useEffect(() => {
    if (rows.length === 0 || rows.some((row) => row.puuid === selected)) return;
    select(rows[0].puuid);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, selected]);

  const hasMore = !short && rows.length === limit;
  const emptyText = short
    ? t("history.shortQuery")
    : searched.trim()
      ? t("history.playerNotFound")
      : t("history.noMatches");

  return (
    <div className="app history">
      <div className="top">
        <label className="search">
          <IconSearch />
          <input
            placeholder={t("history.searchPlayer")}
            aria-label={t("history.searchPlayer")}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setLimit(PAGE);
            }}
          />
        </label>
      </div>
      <div className="layout">
        <div className="list">
          <div className="list-h">
            <span>{t("topbar.history")}</span>
            <span>{formatPlayers(rows.length)}</span>
          </div>
          <div className="list-body">
            {rows.map((row) => (
              <button
                type="button"
                key={row.puuid}
                className={row.puuid === selected ? "prow sel" : "prow"}
                aria-pressed={row.puuid === selected}
                onClick={() => select(row.puuid)}
              >
                <Portrait championId={row.lastChampionId} size="mini" />
                <span className="n">{playerName(row)}</span>
                <span className="c">{formatMatches(row.matches)}</span>
                <span className="t">{formatWhen(row.lastAtMs)}</span>
              </button>
            ))}
            {rows.length === 0 && <p className="empty">{emptyText}</p>}
            {hasMore && (
              <button type="button" className="more" onClick={() => setLimit((count) => count + PAGE)}>
                {t("history.showMore")}
              </button>
            )}
          </div>
        </div>
        {selected === null ? (
          <div className="detail">
            <p className="empty">{t("history.pickPlayer")}</p>
          </div>
        ) : (
          <PlayerPanel
            key={selected}
            puuid={selected}
            saveNote={saveNote}
            deleteNote={deleteNote}
            report={report}
            currentGameId={currentGameId}
          />
        )}
      </div>
    </div>
  );
}

/** Strona gracza: plakietki, pięć pól i wspólne mecze z notatkami. */
function PlayerPanel({
  puuid,
  saveNote,
  deleteNote,
  report,
  currentGameId,
}: {
  puuid: string;
  saveNote: SaveNote;
  deleteNote: DeleteNote;
  report: (drafts: MatchDraft[]) => void;
  currentGameId?: number | null;
}) {
  const [page, setPage] = useState<PlayerPage | null | undefined>(undefined);
  // Notatki znane stronie: z danych, potem aktualizowane po zapisie i usunięciu.
  const [notes, setNotes] = useState<Map<number, NoteRecord>>(new Map());
  const [notesCount, setNotesCount] = useState(0);
  // Otwarte pola notatek: mecz → tekst.
  const [fields, setFields] = useState<Map<number, string>>(new Map());
  // Nieudany zapis albo usunięcie notatki.
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  const { t } = useTranslation();
  // Element, którego dymek jest teraz otwarty do góry (patrz `placeTip`), i ten, na którym
  // stoi wskaźnik.
  const flippedTip = useRef<HTMLElement | null>(null);
  const hoveredTip = useRef<HTMLElement | null>(null);

  // Panel gracza się przewija: dymek elementu przy jego dolnej krawędzi otwiera się nad
  // elementem, bo w dół byłby ucięty. Odległość od krawędzi bywa przy każdym najechaniu inna
  // (panel się przewinął, okno zmieniło rozmiar), więc zawsze liczy się od nowa.
  const placeTip = (panel: HTMLElement, target: HTMLElement | null) => {
    const roomBelow = target
      ? panel.getBoundingClientRect().bottom - target.getBoundingClientRect().bottom
      : Infinity;
    flippedTip.current?.classList.remove("tip-up");
    flippedTip.current = null;
    if (target && roomBelow < TIP_SPACE) {
      target.classList.add("tip-up");
      flippedTip.current = target;
    }
  };

  const tipOver = (event: React.MouseEvent<HTMLDivElement>) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("[data-tip]");
    hoveredTip.current = target;
    placeTip(event.currentTarget, target);
  };

  // Wskaźnik stoi na elemencie, a panel się przewija: dolna krawędź zmienia odległość.
  const tipScroll = (event: React.UIEvent<HTMLDivElement>) => {
    const target = hoveredTip.current;
    if (target?.isConnected) placeTip(event.currentTarget, target);
  };

  useEffect(() => {
    let alive = true;
    setPage(undefined);
    api
      .playerPage(puuid)
      .then((loaded) => {
        if (!alive) return;
        setPage(loaded);
        setNotes(
          new Map(
            loaded.matches
              .filter((match) => match.note)
              .map((match) => [match.line.gameId, match.note as NoteRecord]),
          ),
        );
        setNotesCount(loaded.summary.notesCount);
      })
      .catch(() => {
        if (alive) setPage(null);
      });
    return () => {
      alive = false;
    };
  }, [puuid]);

  const latestReport = useRef(report);
  latestReport.current = report;
  useEffect(() => {
    // Tylko naprawdę zmienione pola: otwarcie i zamknięcie notatki bez zmian nie zapisuje jej
    // ponownie [recenzja pełna].
    latestReport.current(
      [...fields]
        .filter(([gameId, text]) => text.trim() !== "" && text !== (notes.get(gameId)?.text ?? ""))
        .map(([gameId, text]) => ({ puuid, gameId, text })),
    );
  }, [fields, notes, puuid]);

  const openField = (gameId: number, text: string) =>
    setFields((current) => new Map(current).set(gameId, text));
  const closeField = (gameId: number) =>
    setFields((current) => {
      const next = new Map(current);
      next.delete(gameId);
      return next;
    });
  const toggle = (gameId: number) =>
    setOpen((current) => {
      const next = new Set(current);
      if (!next.delete(gameId)) next.add(gameId);
      return next;
    });

  const commit = async (gameId: number, text: string) => {
    try {
      const record = await saveNote(puuid, gameId, text);
      if (!notes.has(gameId)) setNotesCount((count) => count + 1);
      setError(null);
      setNotes((current) => new Map(current).set(gameId, record));
      closeField(gameId);
    } catch (problem) {
      // Nieudany zapis: komunikat nad stroną gracza, pole zostaje otwarte z tekstem.
      setError(message(problem));
    }
  };

  // Kosz: przy edycji usuwa zapisaną notatkę, przy nowym wpisie tylko zamyka pole.
  const trash = async (gameId: number) => {
    if (notes.has(gameId)) {
      try {
        await deleteNote(puuid, gameId);
      } catch (problem) {
        setError(message(problem));
        return;
      }
      setNotes((current) => {
        const next = new Map(current);
        next.delete(gameId);
        return next;
      });
      setNotesCount((count) => Math.max(0, count - 1));
    }
    closeField(gameId);
  };

  const handleKeys =
    (gameId: number) =>
    (event: KeyboardEvent<HTMLInputElement>): void => {
      if (event.key === "Enter") {
        event.preventDefault();
        const text = event.currentTarget.value;
        if (text.trim() !== "") void commit(gameId, text);
      } else if (event.key === "Escape") {
        // Esc porzuca tekst i zamyka pole.
        event.preventDefault();
        closeField(gameId);
      }
    };

  const noteArea = (match: PlayerMatch) => {
    const gameId = match.line.gameId;
    const saved = notes.get(gameId) ?? null;
    const area = (content: ReactNode) => (
      <div className="notearea" data-testid={`note-${gameId}`}>
        {content}
      </div>
    );
    const draft = fields.get(gameId);
    if (draft !== undefined) {
      return area(
        <div className={`field${saved ? " edit" : ""}`}>
          <input
            autoFocus
            value={draft}
            placeholder={t("notes.placeholder")}
            aria-label={t("notes.placeholder")}
            onChange={(event) => openField(gameId, event.target.value)}
            onKeyDown={handleKeys(gameId)}
          />
          <IconButton
            label={t("common.save")}
            kind="btn"
            disabled={draft.trim() === ""}
            onClick={() => void commit(gameId, draft)}
          >
            <IconCheck />
          </IconButton>
          <IconButton label={t("common.delete")} kind="btn danger" onClick={() => void trash(gameId)}>
            <IconTrash />
          </IconButton>
        </div>,
      );
    }
    if (saved) {
      return area(
        <div className="saved">
          <span className="txt">📝 „{saved.text}”</span>
          <IconButton label={t("common.edit")} onClick={() => openField(gameId, saved.text)}>
            <IconEdit />
          </IconButton>
        </div>,
      );
    }
    // Bez notatki: przerywana ramka na całym miejscu edytora, nie przycisk „+” [zgłoszenie 5, pkt 9].
    return area(
      <button
        type="button"
        className="addnote"
        aria-label={t("notes.placeholder")}
        onClick={() => openField(gameId, "")}
      >
        {t("notes.add")}
      </button>,
    );
  };

  const matchBlock = (match: PlayerMatch) => {
    const { line } = match;
    const isOpen = open.has(line.gameId);
    const relation = relationChip(line.isAlly);
    const result = line.statsFetched ? resultChip(line.ownerWin) : null;
    // Tryb z czasem meczu w jednym tekście: „ARAM: Chaos (20:00)”; szkielet nie ma czasu.
    const queue =
      line.durationS === null ? line.queueName : `${line.queueName} (${formatDuration(line.durationS)})`;
    const row = (
      <>
        <span className="chev" aria-hidden="true">
          <IconChevron />
        </span>
        <span className="m-when">
          {line.gameId === currentGameId
            ? formatWhen(line.createdAtMs)
            : formatEncounter(line.createdAtMs, line.gamesSince)}
        </span>
        <span className="m-queue" title={queue}>
          {queue}
        </span>
        <span className="m-rel">
          <Chip kind={relation.kind}>{relation.label}</Chip>
        </span>
        <span className="m-res">
          {result ? <Chip kind={result.kind}>{result.label}</Chip> : <span className="m-none">—</span>}
        </span>
        <span className="m-kda">
          {line.statsFetched ? (
            <>
              <span className="tag">K/D/A</span>
              {formatKda(line)}
            </>
          ) : (
            "—"
          )}
        </span>
        <Portrait championId={line.championId} size="mini" />
      </>
    );
    return (
      <div key={line.gameId} className={isOpen ? "match open" : "match"} data-testid={`match-${line.gameId}`}>
        {/* Każdy wiersz się rozwija [zgłoszenie 5, pkt 9]; mecz bez statystyk ma w miejscu
            szczegółów jedną krótką informację. */}
        <button type="button" className="m-row" aria-expanded={isOpen} onClick={() => toggle(line.gameId)}>
          {row}
        </button>
        {isOpen &&
          (line.statsFetched ? (
            <MatchDetail gameId={line.gameId} puuid={puuid} />
          ) : (
            <div className="mx">
              <span className="mx-t">{t("history.statsPending")}</span>
            </div>
          ))}
        {noteArea(match)}
      </div>
    );
  };

  if (page === undefined) {
    return (
      <div className="detail">
        <p className="empty">{t("common.loading")}</p>
      </div>
    );
  }
  if (page === null) {
    return (
      <div className="detail">
        <p className="empty">{t("history.playerNotFound")}</p>
      </div>
    );
  }

  const { summary } = page;
  const avg = summary.avgKda?.map(decimal).join(" / ") ?? null;
  const champions = summary.champions.slice(0, 3);
  const portrait = champions[0]?.championId ?? page.matches[0]?.line.championId ?? 0;

  return (
    <div
      className="detail"
      onMouseOver={tipOver}
      onScroll={tipScroll}
      onMouseLeave={() => {
        hoveredTip.current = null;
      }}
    >
      {error !== null && (
        <p className="detail-error" role="alert">
          {error}
        </p>
      )}
      <div className="dhead">
        <Portrait championId={portrait} />
        <div className="name">{playerName(page.player)}</div>
        <div className="pf">
          {champions.length > 0 && (
            <span className="pfchip" data-tip={t("history.tip.champions")}>
              {champions.map((champion) => (
                <Fragment key={champion.championId}>
                  <Portrait championId={champion.championId} size="mini" />
                  <span>×{champion.count}</span>
                </Fragment>
              ))}
            </span>
          )}
          <span className="pfchip" data-tip={t("history.tip.notes")}>
            📝 {formatNotes(notesCount)}
          </span>
        </div>
      </div>
      <div className="cells">
        <div className="cell" data-tip={t("common.tip.matches")}>
          <span className="val">{formatMatches(summary.matches)}</span>
        </div>
        <div className="cell" data-tip={t("common.tip.relation")}>
          <span className="val">
            <span className="b">{summary.allies}</span> / <span className="r">{summary.enemies}</span>
          </span>
        </div>
        <div className="cell" data-tip={t("common.tip.balance")}>
          <span className="val">
            <span className="g">{summary.wins}</span> – <span className="r">{summary.losses}</span>
          </span>
        </div>
        <div className="cell" data-tip={t("history.tip.avgKda")}>
          <span className="val avg">
            {avg === null ? (
              "—"
            ) : (
              <>
                <span className="tag">K/D/A</span>
                {avg}
              </>
            )}
          </span>
        </div>
        <div className="cell" data-tip={t("common.tip.lastSharedGame")}>
          <span className="val">{formatWhen(page.player.lastSeenMs)}</span>
        </div>
      </div>
      <div className="sec">{t("common.sharedGames")}</div>
      {page.matches.map(matchBlock)}
    </div>
  );
}
