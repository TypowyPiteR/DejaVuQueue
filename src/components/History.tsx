// Ekran „Historia”: wyszukiwarka graczy, lista graczy i strona wybranego gracza —
// podsumowanie, wspólne mecze rozwijane po kliknięciu i notatki do poszczególnych meczów.
// Enter zapisuje notatkę, Esc porzuca; gdy strona gracza ma zniknąć, niezapisany tekst jest zapisywany [D20].

import { Fragment, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { KeyboardEvent } from "react";
import { api } from "../api";
import { message } from "../lib/errors";
import { formatMatches, formatNotes, formatPlayers, formatWhen } from "../lib/format";
import type { MatchDraft } from "../lib/notes";
import { playerName } from "../lib/players";
import { decimal } from "../lib/stats";
import type { NoteRecord, PlayerListRow, PlayerMatch, PlayerPage } from "../types";
import { HistoryMatch } from "./HistoryMatch";
import { AddNoteButton, NoteArea, NoteField, SavedNote } from "./NoteArea";
import { IconSearch } from "./ui/Icons";
import { Kda } from "./ui/Kda";
import { Portrait } from "./ui/Portrait";
import { useNoteEditing } from "./useNoteEditing";
import { usePlayerPage } from "./usePlayerPage";
import { useTipPlacement } from "./useTipPlacement";

/** Ilu graczy pokazuje lista naraz. */
const PAGE = 60;
/** Czas od ostatniego znaku do wyszukania. */
const SEARCH_DELAY_MS = 150;

type SaveNote = (puuid: string, gameId: number, text: string) => Promise<NoteRecord>;
type DeleteNote = (puuid: string, gameId: number) => Promise<boolean>;

export function History({
  saveNote,
  deleteNote,
  onDraftsChange,
  currentGameId,
  refreshKey,
}: {
  saveNote: SaveNote;
  deleteNote: DeleteNote;
  /** Zgłasza niezapisany tekst notatek — nadrzędny widok zapisuje go, zanim ekran zniknie [D20]. */
  onDraftsChange?: (drafts: MatchDraft[]) => void;
  /** Mecz trwający (wybór, start, gra): jego wiersz ma godzinę, nie „poprzedni mecz”
   *  [zgłoszenie 21, recenzja]. */
  currentGameId?: number | null;
  /** Zmienia się z nowym stanem aplikacji: lista graczy i strona wybranego gracza są wtedy
   *  wczytywane od nowa (statystyki meczu policzone w tle przy otwartej „Historii”)
   *  [zadanie #47]. Bez tego propu ekran działa jak dotąd. */
  refreshKey?: unknown;
}) {
  const [query, setQuery] = useState("");
  const [searched, setSearched] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const [rows, setRows] = useState<PlayerListRow[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  // Komunikat nieudanego zapisu szkicu przy zmianie strony gracza.
  const [selectError, setSelectError] = useState<string | null>(null);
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
  }, [searched, limit, short, refreshKey]);

  const report = (current: MatchDraft[]) => {
    drafts.current = current;
    reportUp.current?.(current);
  };

  // Niezapisany tekst notatki na stronie, która znika, jest zapisywany [D20]. Gdy zapis się
  // nie uda, strona zostaje z tekstem w polu i komunikatem — szkic nie przepada.
  const select = async (puuid: string) => {
    if (puuid === selected) return;
    const leaving = drafts.current.filter((note) => note.text.trim() !== "");
    if (leaving.length > 0) {
      try {
        await Promise.all(leaving.map((note) => saveNote(note.puuid, note.gameId, note.text)));
      } catch (problem) {
        setSelectError(message(problem));
        return;
      }
    }
    setSelectError(null);
    report([]);
    setSelected(puuid);
  };

  // Pierwszy gracz listy ma od razu swoją stronę; gracz, którego nie ma już na liście
  // (np. po wyszukaniu), ustępuje pierwszemu z listy — przez `select`, żeby niezapisany tekst
  // znikającej strony został zapisany [recenzja pełna].
  useEffect(() => {
    if (rows.length === 0 || rows.some((row) => row.puuid === selected)) return;
    void select(rows[0].puuid);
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
                onClick={() => void select(row.puuid)}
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
            refreshKey={refreshKey}
            switchError={selectError}
            onSwitchErrorCleared={() => setSelectError(null)}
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
  refreshKey,
  switchError,
  onSwitchErrorCleared,
}: {
  puuid: string;
  saveNote: SaveNote;
  deleteNote: DeleteNote;
  report: (drafts: MatchDraft[]) => void;
  currentGameId?: number | null;
  /** Sygnał nowego stanu aplikacji — ponawia wczytanie strony tego gracza [zadanie #47]. */
  refreshKey?: unknown;
  /** Komunikat nieudanego zapisu szkicu przy zmianie gracza. */
  switchError?: string | null;
  onSwitchErrorCleared?: () => void;
}) {
  // Notatki znane stronie: z danych, potem aktualizowane po zapisie i usunięciu.
  const { notes, setNotes, errors, clearErrors, commit, trash } = useNoteEditing<number>({
    save: (gameId, text) => saveNote(puuid, gameId, text),
    remove: (gameId) => deleteNote(puuid, gameId),
  });
  const [notesCount, setNotesCount] = useState(0);
  // Otwarte pola notatek: mecz → tekst.
  const [fields, setFields] = useState<Map<number, string>>(new Map());
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  const { t } = useTranslation();
  const { tipOver, tipScroll, tipLeave } = useTipPlacement();

  const loaded = (page: PlayerPage) => {
    setNotes(
      new Map(
        page.matches
          .filter((match) => match.note)
          .map((match) => [match.line.gameId, match.note as NoteRecord]),
      ),
    );
    setNotesCount(page.summary.notesCount);
  };
  const page = usePlayerPage(puuid, loaded, refreshKey);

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

  const commitField = async (gameId: number, text: string) => {
    const had = notes.has(gameId);
    if (!(await commit(gameId, text))) return;
    if (!had) setNotesCount((count) => count + 1);
    clearErrors();
    onSwitchErrorCleared?.();
    closeField(gameId);
  };

  // Kosz: przy edycji usuwa zapisaną notatkę, przy nowym wpisie tylko zamyka pole.
  const trashField = async (gameId: number) => {
    const outcome = await trash(gameId);
    if (outcome === "failed") return;
    if (outcome === "deleted") setNotesCount((count) => Math.max(0, count - 1));
    clearErrors();
    onSwitchErrorCleared?.();
    closeField(gameId);
  };

  const handleKeys =
    (gameId: number) =>
    (event: KeyboardEvent<HTMLInputElement>): void => {
      if (event.key === "Enter") {
        event.preventDefault();
        const text = event.currentTarget.value;
        if (text.trim() !== "") void commitField(gameId, text);
      } else if (event.key === "Escape") {
        // Esc porzuca tekst i zamyka pole.
        event.preventDefault();
        closeField(gameId);
      }
    };

  const noteArea = (match: PlayerMatch) => {
    const gameId = match.line.gameId;
    const saved = notes.get(gameId) ?? null;
    const draft = fields.get(gameId);
    let content;
    if (draft !== undefined) {
      content = (
        <NoteField
          value={draft}
          saved={saved !== null}
          placeholder={t("notes.placeholder")}
          ariaLabel={t("notes.placeholder")}
          autoFocus
          onChange={(text) => openField(gameId, text)}
          onKeyDown={handleKeys(gameId)}
          onSave={() => void commitField(gameId, draft)}
          onDelete={() => void trashField(gameId)}
        />
      );
    } else if (saved) {
      content = <SavedNote note={saved} onEdit={() => openField(gameId, saved.text)} />;
    } else {
      // Bez notatki: przerywana ramka na całym miejscu edytora, nie przycisk „+” [zgłoszenie 5, pkt 9].
      content = (
        <AddNoteButton label={t("notes.placeholder")} onClick={() => openField(gameId, "")} />
      );
    }
    return <NoteArea testId={`note-${gameId}`}>{content}</NoteArea>;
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
  const panelErrors = [...errors.values()];
  const error = switchError ?? (panelErrors.length > 0 ? panelErrors[panelErrors.length - 1] : null);

  return (
    <div className="detail" onMouseOver={tipOver} onScroll={tipScroll} onMouseLeave={tipLeave}>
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
            <Kda value={avg} tag={false} />
          </span>
        </div>
        <div className="cell" data-tip={t("common.tip.lastSharedGame")}>
          <span className="val">{formatWhen(page.player.lastSeenMs)}</span>
        </div>
      </div>
      <div className="sec">{t("common.sharedGames")}</div>
      {page.matches.map((match) => (
        <HistoryMatch
          key={match.line.gameId}
          match={match}
          puuid={puuid}
          currentGameId={currentGameId}
          isOpen={open.has(match.line.gameId)}
          onToggle={() => toggle(match.line.gameId)}
        >
          {noteArea(match)}
        </HistoryMatch>
      ))}
    </div>
  );
}
