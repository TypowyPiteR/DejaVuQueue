// Ekran „Koniec gry”: dane zakończonego meczu i szybkie notatki do graczy.
// Enter zapisuje i przechodzi do następnego gracza, Tab pomija (przechodzi dalej bez zapisu),
// Esc zamyka pole bez zapisu, haczyk zapisuje, kosz czyści nowy wpis albo usuwa zapisaną notatkę,
// ołówek edytuje.

import { useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { formatDuration, formatKda, formatMatches, formatOlderNotes } from "../lib/format";
import { playerName } from "../lib/players";
import type { NoteRecord, PostgamePlayer, PostgameView } from "../types";
import { AddNoteButton, NoteArea, NoteField, SavedNote } from "./NoteArea";
import { Chip, resultChip } from "./ui/Chip";
import { Kda } from "./ui/Kda";
import { Portrait } from "./ui/Portrait";
import { useNoteEditing } from "./useNoteEditing";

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
  const { notes, errors, commit, trash } = useNoteEditing<string>({
    initialNotes: new Map(
      players.filter((player) => player.note).map((player) => [player.puuid, player.note as NoteRecord]),
    ),
    save: (puuid, text) => saveNote(puuid, text),
    remove: (puuid) => deleteNote(puuid),
  });
  const [drafts, setDrafts] = useState<Drafts>(() => new Map(initialDrafts));
  // Pola w trybie edycji istniejącej notatki (złote).
  const [editing, setEditing] = useState<ReadonlySet<string>>(new Set());
  const inputs = useRef(new Map<string, HTMLInputElement>());
  // Miejsca pól notatek: gdy pole się zamyka, fokus przechodzi na to, co je zastąpiło.
  const areas = useRef(new Map<string, HTMLDivElement>());
  const focusAfterRender = useRef<string | null>(null);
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

  // Fokus na pole/ramkę gracza: otwarte pole dostaje kursor na końcu, zamknięte — swój
  // przycisk („Dodaj notatkę” albo „Edytuj”), żeby Enter/Tab prowadziły do następnego gracza.
  const focusPlayer = (index: number) => {
    const player = players[index];
    const input = inputs.current.get(player.puuid);
    if (input) {
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    } else {
      areas.current.get(player.puuid)?.querySelector<HTMLElement>("button")?.focus();
    }
  };

  const commitField = async (puuid: string, text: string) => {
    if (!(await commit(puuid, text))) return;
    dropDraft(puuid);
    stopEditing(puuid);
  };

  // Kosz: przy edycji usuwa zapisaną notatkę, przy nowym wpisie zamyka pole.
  const trashField = async (player: PostgamePlayer) => {
    const outcome = await trash(player.puuid);
    if (outcome === "failed") return;
    focusAfterRender.current = player.puuid;
    dropDraft(player.puuid);
    stopEditing(player.puuid);
  };

  const handleKeys = (player: PostgamePlayer, index: number) => (event: React.KeyboardEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    if (event.key === "Enter") {
      // Enter zapisuje i przechodzi do następnego gracza (design §8.3).
      event.preventDefault();
      const text = input.value;
      const next = index + 1 < players.length ? index + 1 : null;
      if (text.trim() !== "") {
        if (next !== null) focusPlayer(next);
        else focusAfterRender.current = player.puuid;
        void commitField(player.puuid, text);
      } else {
        // Puste pole się zamyka (wraca ramka), a kursor idzie do następnego gracza.
        if (next !== null) focusPlayer(next);
        else focusAfterRender.current = player.puuid;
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
      // Tab pomija pole: przechodzi do następnego/poprzedniego gracza bez zapisywania tekstu.
      // Za skrajnym graczem fokus idzie dalej domyślnym zachowaniem przeglądarki.
      const next = event.shiftKey ? index - 1 : index + 1;
      if (next < 0 || next >= players.length) return;
      event.preventDefault();
      focusPlayer(next);
    }
  };

  const result = (win: boolean | null) => {
    if (win === null) return <span className="val">—</span>;
    const chip = resultChip(win);
    return <Chip kind={chip.kind}>{chip.label}</Chip>;
  };
  const kda = (player: PostgamePlayer) =>
    player.kills === null || player.deaths === null || player.assists === null
      ? null
      : formatKda({ kills: player.kills, deaths: player.deaths, assists: player.assists });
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
          <Kda value={kda(player)} />
        </span>
      </div>
      <div className="cell">{last}</div>
    </div>
  );

  const noteArea = (player: PostgamePlayer, index: number) => {
    const saved = notes.get(player.puuid);
    let content;
    if (!saved && !isOpen(player)) {
      content = (
        <AddNoteButton
          label={t("notes.addForPlayer", { name: playerName(player) })}
          testId={`note-add-${player.puuid}`}
          onClick={() => openNew(player)}
        />
      );
    } else if (saved && !editing.has(player.puuid)) {
      content = (
        <SavedNote
          note={saved}
          onEdit={() => {
            setDraft(player.puuid, saved.text);
            focusAfterRender.current = player.puuid;
            setEditing((current) => new Set(current).add(player.puuid));
          }}
        />
      );
    } else {
      const value = drafts.get(player.puuid) ?? "";
      const editingThis = editing.has(player.puuid);
      content = (
        <NoteField
          value={value}
          saved={editingThis}
          placeholder={t("notes.placeholder")}
          ariaLabel={t("notes.forPlayer", { name: playerName(player) })}
          inputRef={(element) => {
            if (element) inputs.current.set(player.puuid, element);
            else inputs.current.delete(player.puuid);
          }}
          // Kursor od razu w pierwszym polu.
          autoFocus={index === present[0]}
          onChange={(text) => setDraft(player.puuid, text)}
          onKeyDown={handleKeys(player, index)}
          onSave={() => void commitField(player.puuid, value)}
          onDelete={() => void trashField(player)}
        />
      );
    }
    const error = errors.get(player.puuid);
    return (
      <NoteArea
        testId={`note-field-${player.puuid}`}
        areaRef={(element) => {
          if (element) areas.current.set(player.puuid, element);
          else areas.current.delete(player.puuid);
        }}
      >
        {content}
        {error !== undefined && (
          <p className="note-error" role="alert">
            {error}
          </p>
        )}
      </NoteArea>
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
