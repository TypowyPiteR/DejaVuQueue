// Ekran „Koniec gry”: dane zakończonego meczu i szybkie notatki do graczy.
// Enter zapisuje i przechodzi do pola następnego gracza, Tab pomija, Esc zamyka pole bez zapisu,
// haczyk zapisuje, kosz czyści nowy wpis albo usuwa zapisaną notatkę, ołówek edytuje.

import { useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { message } from "../lib/errors";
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
  onActivity,
  onEditingChange,
  initialDrafts,
}: {
  view: PostgameView;
  saveNote: (puuid: string, text: string) => Promise<NoteRecord>;
  deleteNote: (puuid: string) => Promise<boolean>;
  /** Zgłasza bieżące teksty w polach — nadrzędny widok zapisuje je, zanim ekran zniknie [D20]. */
  onDraftsChange?: (drafts: Drafts) => void;
  /** Szkice, które zostały w App (np. nieudany zapis przed powrotem z Ustawień). */
  initialDrafts?: ReadonlyMap<string, string>;
  /** Akcja przy polu notatki (otwarcie, wpis, zamknięcie) — rdzeń od nowa liczy czas bezczynności
   *  tego ekranu [zgłoszenie 9, pkt 8]. */
  onActivity?: () => void;
  /** Jakiekolwiek pole notatki jest otwarte — rdzeń stoi wtedy z zegarem bezczynności tego
   *  ekranu, a po zamknięciu pola liczy od nowa (słowa użytkownika z 2026-12-23). */
  onEditingChange?: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const players = view.players;
  // Notatki znane ekranowi: z widoku, potem aktualizowane po zapisie i usunięciu.
  const [notes, setNotes] = useState<Map<string, NoteRecord>>(
    () => new Map(players.filter((player) => player.note).map((player) => [player.puuid, player.note as NoteRecord])),
  );
  const [drafts, setDrafts] = useState<Drafts>(() => new Map(initialDrafts));
  // Pola w trybie edycji istniejącej notatki (złote).
  const [editing, setEditing] = useState<ReadonlySet<string>>(new Set());
  const inputs = useRef(new Map<string, HTMLInputElement>());
  // Miejsca pól notatek: gdy pole się zamyka, fokus przechodzi na to, co je zastąpiło.
  const areas = useRef(new Map<string, HTMLDivElement>());
  const focusAfterRender = useRef<string | null>(null);
  // Nieudany zapis albo usunięcie: komunikat przy polu gracza.
  const [errors, setErrors] = useState<Map<string, string>>(new Map());
  const report = useRef(onDraftsChange);
  report.current = onDraftsChange;

  useEffect(() => {
    report.current?.(drafts);
  }, [drafts]);

  // Aktywność przy polu notatki [zgłoszenie 9, pkt 8]: otwarcie pola, wpis i zamknięcie startują
  // w rdzeniu zegar bezczynności ekranu. Samo pokazanie ekranu nie jest aktywnością.
  const activity = useRef(onActivity);
  activity.current = onActivity;
  const shown = useRef(false);
  useEffect(() => {
    if (shown.current) activity.current?.();
    shown.current = true;
  }, [editing, drafts]);

  // Otwarte pole wstrzymuje w rdzeniu zegar bezczynności; zgłaszane także przy pokazaniu ekranu
  // (pole zamknięte), żeby rdzeń nie został ze stanem „otwarte” po ponownym załadowaniu interfejsu.
  const editingOpen = editing.size > 0;
  const reportEditing = useRef(onEditingChange);
  reportEditing.current = onEditingChange;
  useEffect(() => {
    reportEditing.current?.(editingOpen);
  }, [editingOpen]);
  // Ekran znika z widoku (ustawienia, „Historia”, kolejna gra) razem z otwartym polem: rdzeń ma
  // wiedzieć, że pola już nie ma — wstrzymanie zegara nie przeżywa edytora.
  useEffect(() => () => reportEditing.current?.(false), []);

  // Pole, które pojawiło się po kliknięciu ramki albo „Edytuj”, dostaje kursor na końcu tekstu;
  // gdy pole właśnie się zamknęło, fokus wraca na element, który zajął jego miejsce.
  useEffect(() => {
    const puuid = focusAfterRender.current;
    if (!puuid) return;
    const input = inputs.current.get(puuid);
    if (input) {
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    } else {
      areas.current.get(puuid)?.querySelector<HTMLElement>("button")?.focus();
    }
    focusAfterRender.current = null;
  }, [editing, notes]);

  const fail = (puuid: string, problem: unknown) =>
    setErrors((current) => new Map(current).set(puuid, message(problem)));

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

  // Fokus na pole następnego otwartego gracza; gdy takiego nie ma, po zamknięciu tego pola fokus
  // wraca na element, który go zastąpi (ramka „Dodaj notatkę” albo ołówek).
  const focusRelative = (index: number, direction: 1 | -1) => {
    const next = nextFieldIndex(index, present, direction);
    if (next !== null) inputs.current.get(players[next].puuid)?.focus();
    else focusAfterRender.current = players[index].puuid;
  };

  const commit = async (puuid: string, text: string) => {
    try {
      const record = await saveNote(puuid, text);
      setErrors((current) => {
        const next = new Map(current);
        next.delete(puuid);
        return next;
      });
      setNotes((current) => new Map(current).set(puuid, record));
      dropDraft(puuid);
      stopEditing(puuid);
    } catch (problem) {
      // Nieudany zapis: komunikat przy polu, a tekst zostaje w polu.
      fail(puuid, problem);
    }
  };

  // Kosz: przy edycji usuwa zapisaną notatkę, przy nowym wpisie zamyka pole.
  const trash = async (player: PostgamePlayer) => {
    if (notes.has(player.puuid)) {
      try {
        await deleteNote(player.puuid);
      } catch (problem) {
        fail(player.puuid, problem);
        return;
      }
      setNotes((current) => {
        const next = new Map(current);
        next.delete(player.puuid);
        return next;
      });
    }
    focusAfterRender.current = player.puuid;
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
        focusRelative(index, 1);
        void commit(player.puuid, text);
      } else {
        // Puste pole się zamyka (wraca ramka), a kursor idzie do następnego otwartego pola.
        focusRelative(index, 1);
        dropDraft(player.puuid);
        stopEditing(player.puuid);
      }
    } else if (event.key === "Escape") {
      // Esc zamyka pole bez zapisu i porzuca tekst.
      event.preventDefault();
      focusAfterRender.current = player.puuid;
      dropDraft(player.puuid);
      stopEditing(player.puuid);
    } else if (event.key === "Tab") {
      // Tab przechodzi do pola następnego gracza tylko wtedy, gdy takie jest otwarte;
      // w przeciwnym razie przeglądarka prowadzi dalej (na „Zapisz”).
      if (nextFieldIndex(index, present, event.shiftKey ? -1 : 1) === null) return;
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
      {/* Zgłoszenie 9, pkt 14: wynik drużyny tego gracza, nie użytkownika na każdej karcie. */}
      <div className="cell">{result(player.win)}</div>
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
      <div
        className="notearea"
        data-testid={`note-field-${player.puuid}`}
        ref={(element) => {
          if (element) areas.current.set(player.puuid, element);
          else areas.current.delete(player.puuid);
        }}
      >
        {content}
        {errors.get(player.puuid) !== undefined && (
          <p className="note-error" role="alert">
            {errors.get(player.puuid)}
          </p>
        )}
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
