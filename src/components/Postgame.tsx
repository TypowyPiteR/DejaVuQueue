// Ekran „Koniec gry”: dane zakończonego meczu i szybkie notatki do graczy.
// Enter zapisuje i przechodzi do pola następnego gracza, Tab pomija, Esc zamyka pole bez zapisu,
// haczyk zapisuje, kosz czyści nowy wpis albo usuwa zapisaną notatkę, ołówek edytuje.

import { useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { formatDuration, formatKda, formatMatches, formatOlderNotes } from "../lib/format";
import { nextFieldIndex } from "../lib/notes";
import { playerName } from "../lib/players";
import type { NoteRecord, PostgamePlayer, PostgameView } from "../types";
import { Chip, resultChip } from "./ui/Chip";
import { IconCheck, IconEdit, IconTrash } from "./ui/Icons";
import { IconButton } from "./ui/IconButton";
import { Portrait } from "./ui/Portrait";

type Drafts = Map<string, string>;

export function Postgame({
  view,
  saveNote,
  deleteNote,
  onDraftsChange,
}: {
  view: PostgameView;
  saveNote: (puuid: string, text: string) => Promise<NoteRecord>;
  deleteNote: (puuid: string) => Promise<boolean>;
  /** Zgłasza bieżące teksty w polach — nadrzędny widok zapisuje je, zanim ekran zniknie [D20]. */
  onDraftsChange?: (drafts: Drafts) => void;
}) {
  const { t } = useTranslation();
  const players = view.players;
  // Notatki znane ekranowi: z widoku, potem aktualizowane po zapisie i usunięciu.
  const [notes, setNotes] = useState<Map<string, NoteRecord>>(
    () => new Map(players.filter((player) => player.note).map((player) => [player.puuid, player.note as NoteRecord])),
  );
  const [drafts, setDrafts] = useState<Drafts>(new Map());
  // Pola w trybie edycji istniejącej notatki (złote).
  const [editing, setEditing] = useState<ReadonlySet<string>>(new Set());
  const inputs = useRef(new Map<string, HTMLInputElement>());
  const focusAfterRender = useRef<string | null>(null);
  const report = useRef(onDraftsChange);
  report.current = onDraftsChange;

  useEffect(() => {
    report.current?.(drafts);
  }, [drafts]);

  // Pole, które pojawiło się po kliknięciu „Edytuj”, dostaje kursor na końcu tekstu.
  useEffect(() => {
    const puuid = focusAfterRender.current;
    if (!puuid) return;
    const input = inputs.current.get(puuid);
    input?.focus();
    input?.setSelectionRange(input.value.length, input.value.length);
    focusAfterRender.current = null;
  }, [editing, notes]);

  const setDraft = (puuid: string, text: string) =>
    setDrafts((current) => new Map(current).set(puuid, text));
  const dropDraft = (puuid: string) =>
    setDrafts((current) => {
      const next = new Map(current);
      next.delete(puuid);
      return next;
    });
  const stopEditing = (puuid: string) =>
    setEditing((current) => {
      const next = new Set(current);
      next.delete(puuid);
      return next;
    });

  // Pole tekstowe jest otwarte tylko po kliknięciu ramki „Dodaj notatkę” albo „Edytuj”;
  // bez tego na miejscu edytora jest przerywana ramka [zgłoszenie 5, pkt 8].
  const isOpen = (player: PostgamePlayer) => editing.has(player.puuid);
  // Otwiera pole nowej notatki (z tekstem zostawionym w szkicu, jeśli jakiś był).
  const openNew = (player: PostgamePlayer) => {
    setDraft(player.puuid, drafts.get(player.puuid) ?? "");
    focusAfterRender.current = player.puuid;
    setEditing((current) => new Set(current).add(player.puuid));
  };
  const present = players.map((player, index) => (isOpen(player) ? index : -1)).filter((index) => index >= 0);

  const focusRelative = (index: number, direction: 1 | -1) => {
    const next = nextFieldIndex(index, present, direction);
    if (next !== null) inputs.current.get(players[next].puuid)?.focus();
  };

  const commit = async (puuid: string, text: string) => {
    const record = await saveNote(puuid, text);
    setNotes((current) => new Map(current).set(puuid, record));
    dropDraft(puuid);
    stopEditing(puuid);
  };

  // Kosz: przy edycji usuwa zapisaną notatkę, przy nowym wpisie czyści pole.
  const trash = async (player: PostgamePlayer) => {
    if (notes.has(player.puuid)) {
      await deleteNote(player.puuid);
      setNotes((current) => {
        const next = new Map(current);
        next.delete(player.puuid);
        return next;
      });
    }
    dropDraft(player.puuid);
    stopEditing(player.puuid);
  };

  const handleKeys = (player: PostgamePlayer, index: number) => (event: React.KeyboardEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    if (event.key === "Enter") {
      // Enter zapisuje i przechodzi do pola następnego gracza.
      event.preventDefault();
      const text = input.value;
      if (text.trim() !== "") {
        void commit(player.puuid, text).then(() => focusRelative(index, 1));
      } else {
        // Puste pole się zamyka (wraca ramka), a kursor idzie do następnego otwartego pola.
        dropDraft(player.puuid);
        stopEditing(player.puuid);
        focusRelative(index, 1);
      }
    } else if (event.key === "Escape") {
      // Esc zamyka pole bez zapisu i porzuca tekst.
      event.preventDefault();
      dropDraft(player.puuid);
      stopEditing(player.puuid);
      input.blur();
    } else if (event.key === "Tab") {
      // Tab pomija pole bez zapisu.
      event.preventDefault();
      focusRelative(index, event.shiftKey ? -1 : 1);
    }
  };

  const result = (win: boolean | null) => {
    if (win === null) return <span className="val">—</span>;
    const chip = resultChip(win);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };
  const kda = (player: PostgamePlayer) =>
    player.kills === null || player.deaths === null || player.assists === null ? (
      <span>—</span>
    ) : (
      <span>{formatKda({ kills: player.kills, deaths: player.deaths, assists: player.assists })}</span>
    );
  const third = (player: PostgamePlayer) =>
    view.ownerWin === null ? (
      <span className="val">—</span>
    ) : (
      <span className="val">{formatMatches(player.matchesAfter)}</span>
    );

  const head = (player: PostgamePlayer, isMe: boolean) => (
    <div className="head">
      <Portrait championId={player.championId} />
      <span className="name">{playerName(player)}</span>
      {isMe && <span className="me">{t("common.me")}</span>}
      {!isMe && player.olderNotesCount > 0 && <span className="prev">📝 {formatOlderNotes(player.olderNotesCount)}</span>}
    </div>
  );
  const cells = (player: PostgamePlayer, last: React.ReactNode) => (
    <div className="cells">
      <div className="cell">{result(view.ownerWin)}</div>
      <div className="cell">
        <span className="val kda">
          <span className="tag">K/D/A</span>
          {kda(player)}
        </span>
      </div>
      <div className="cell">{last}</div>
    </div>
  );

  const noteArea = (player: PostgamePlayer, index: number) => {
    const saved = notes.get(player.puuid);
    const area = (content: React.ReactNode) => (
      <div className="notearea" data-testid={`note-field-${player.puuid}`}>
        {content}
      </div>
    );
    if (!saved && !isOpen(player)) {
      return area(
        <button
          type="button"
          className="addnote"
          data-testid={`note-add-${player.puuid}`}
          aria-label={t("notes.addForPlayer", { name: playerName(player) })}
          onClick={() => openNew(player)}
        >
          {t("notes.add")}
        </button>,
      );
    }
    if (saved && !editing.has(player.puuid)) {
      return area(
        <div className="saved">
          <span className="txt">📝 „{saved.text}”</span>
          <IconButton
            label={t("common.edit")}
            onClick={() => {
              setDraft(player.puuid, saved.text);
              focusAfterRender.current = player.puuid;
              setEditing((current) => new Set(current).add(player.puuid));
            }}
          >
            <IconEdit />
          </IconButton>
        </div>,
      );
    }
    const value = drafts.get(player.puuid) ?? "";
    const editingThis = editing.has(player.puuid);
    return area(
      <div className={`field${editingThis ? " edit" : ""}`}>
        <input
          ref={(element) => {
            if (element) inputs.current.set(player.puuid, element);
            else inputs.current.delete(player.puuid);
          }}
          value={value}
          placeholder={t("notes.placeholder")}
          aria-label={t("notes.forPlayer", { name: playerName(player) })}
          // Kursor od razu w pierwszym polu.
          autoFocus={index === present[0]}
          onChange={(event) => setDraft(player.puuid, event.target.value)}
          onKeyDown={handleKeys(player, index)}
        />
        <IconButton
          label={t("common.save")}
          kind="btn"
          disabled={value.trim() === ""}
          onClick={() => void commit(player.puuid, value)}
        >
          <IconCheck />
        </IconButton>
        <IconButton
          label={t("common.delete")}
          kind="btn danger"
          onClick={() => void trash(player)}
        >
          <IconTrash />
        </IconButton>
      </div>,
    );
  };

  const playerCard = (player: PostgamePlayer) => (
    <div className="pcard" key={player.puuid}>
      {head(player, false)}
      {cells(player, third(player))}
      {noteArea(player, players.indexOf(player))}
    </div>
  );

  return (
    <div className="app post">
      {/* Blok kart ma górny limit wysokości liczony dla liczby kart w pełniejszej kolumnie. */}
      <div
        className="cols"
        style={
          {
            "--cards": Math.max(
              1 + players.filter((player) => player.isAlly).length,
              players.filter((player) => !player.isAlly).length,
            ),
          } as CSSProperties
        }
      >
        <div className="col with">
          <div className="coltitle">{t("common.allies")}</div>
          <div className="pcard" data-testid="note-field-ja">
            {head(view.me, true)}
            {cells(view.me, <span className="val">{view.durationS === null ? "—" : formatDuration(view.durationS)}</span>)}
          </div>
          {players.filter((player) => player.isAlly).map(playerCard)}
        </div>
        <div className="col vs">
          <div className="coltitle">{t("common.enemies")}</div>
          {players.filter((player) => !player.isAlly).map(playerCard)}
        </div>
      </div>
    </div>
  );
}
