import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { describe, expect, it, vi } from "vitest";
import { postgamePlayer as player } from "../test/fixtures";
import type { NoteRecord, PostgameView } from "../types";
import { Postgame } from "./Postgame";

const note: NoteRecord = {
  id: 4,
  puuid: "e1",
  gameId: 3,
  text: "Yasuo jak zawsze na froncie",
  createdAtMs: 1,
  updatedAtMs: 2,
};

const view: PostgameView = {
  gameId: 3,
  queueName: "ARAM",
  ownerWin: true,
  durationS: 1500,
  me: { ...player("ja", true), gameName: "TwojNick", kills: 7, deaths: 4, assists: 22 },
  players: [
    player("p1", true, { olderNotesCount: 1 }),
    player("p2", true, { matchesAfter: 1 }),
    player("e1", false, { note, olderNotesCount: 1 }),
  ],
};

function setup(postgame: PostgameView = view) {
  const saveNote = vi.fn(async (puuid: string, text: string): Promise<NoteRecord> => ({
    id: 9,
    puuid,
    gameId: 3,
    text,
    createdAtMs: 1,
    updatedAtMs: 2,
  }));
  const deleteNote = vi.fn(async () => true);
  const onDraftsChange = vi.fn();
  render(<Postgame view={postgame} saveNote={saveNote} deleteNote={deleteNote} onDraftsChange={onDraftsChange} />);
  return { saveNote, deleteNote, onDraftsChange };
}

function field(puuid: string): HTMLElement {
  return screen.getByTestId(`note-field-${puuid}`);
}

function box(puuid: string): HTMLElement {
  return screen.getByTestId(`note-add-${puuid}`);
}

describe("Postgame", () => {
  it("po przegranej sojusznicy mają „Porażka”, a przeciwnicy „Zwycięstwo”", () => {
    // Zgłoszenie 9, pkt 14 — wynik każdej karty należy do drużyny tego gracza.
    const loss: PostgameView = {
      ...view,
      ownerWin: false,
      me: { ...view.me, win: false },
      players: view.players.map((player) => ({ ...player, win: !player.isAlly })),
    };

    setup(loss);

    const allies = within(document.querySelector(".col.with") as HTMLElement);
    const enemies = within(document.querySelector(".col.vs") as HTMLElement);
    expect(allies.getAllByText("Porażka")).toHaveLength(3);
    expect(allies.queryByText("Zwycięstwo")).toBeNull();
    expect(enemies.getAllByText("Zwycięstwo")).toHaveLength(1);
    expect(enemies.queryByText("Porażka")).toBeNull();
  });

  it("zgłasza aktywność przy polu notatki: otwarcie, każdy wpis i zamknięcie", async () => {
    // Zgłoszenie 9, pkt 8: „Koniec gry” znika po 30 s bezczynności — te akcje gracza startują
    // w rdzeniu zegar od nowa. Samo pokazanie ekranu nie jest aktywnością.
    const onActivity = vi.fn();
    render(
      <Postgame
        view={view}
        saveNote={vi.fn<(puuid: string, text: string) => Promise<NoteRecord>>()}
        deleteNote={vi.fn<(puuid: string) => Promise<boolean>>()}
        onDraftsChange={vi.fn()}
        onActivity={onActivity}
      />,
    );
    expect(onActivity).not.toHaveBeenCalled();

    await userEvent.click(screen.getByTestId("note-add-p1"));
    expect(onActivity).toHaveBeenCalledTimes(1);

    await userEvent.type(screen.getByRole("textbox"), "abc");
    expect(onActivity).toHaveBeenCalledTimes(4);

    await userEvent.keyboard("{Escape}");
    expect(onActivity).toHaveBeenCalledTimes(5);
  });

  it("zgłasza otwarcie i zamknięcie pola notatki — otwarte pole wstrzymuje w rdzeniu zegar bezczynności", async () => {
    // Słowa użytkownika z 2026-12-23: „gdy otworzono edytor, resetuj zegar i startuj dopiero po
    // zapisaniu”. Przy pokazaniu ekranu pole jest zamknięte: rdzeń dostaje „false”, żeby stan po
    // ponownym załadowaniu interfejsu wrócił do prawdy.
    const onEditingChange = vi.fn();
    render(
      <Postgame
        view={view}
        saveNote={vi.fn<(puuid: string, text: string) => Promise<NoteRecord>>()}
        deleteNote={vi.fn<(puuid: string) => Promise<boolean>>()}
        onDraftsChange={vi.fn()}
        onEditingChange={onEditingChange}
      />,
    );
    expect(onEditingChange).toHaveBeenLastCalledWith(false);

    await userEvent.click(screen.getByTestId("note-add-p1"));
    expect(onEditingChange).toHaveBeenLastCalledWith(true);

    await userEvent.keyboard("{Escape}");
    expect(onEditingChange).toHaveBeenLastCalledWith(false);
  });

  it("w StrictMode (podwójne efekty, jak w aplikacji) sygnał „pole otwarte” znaczy to samo", async () => {
    const onEditingChange = vi.fn();
    render(
      <StrictMode>
        <Postgame
          view={view}
          saveNote={vi.fn<(puuid: string, text: string) => Promise<NoteRecord>>()}
          deleteNote={vi.fn<(puuid: string) => Promise<boolean>>()}
          onEditingChange={onEditingChange}
        />
      </StrictMode>,
    );
    // Podwójny efekt przy montowaniu zgłasza dwa razy „zamknięte” — nigdy „otwarte”.
    expect(onEditingChange.mock.calls.every(([open]) => open === false)).toBe(true);

    await userEvent.click(screen.getByTestId("note-add-p1"));
    expect(onEditingChange).toHaveBeenLastCalledWith(true);
  });

  it("zgłasza zamknięcie pola, gdy ekran znika z widoku — wstrzymanie zegara nie przeżywa edytora", async () => {
    // Trzecia recenzja: z otwartym polem przechodzimy do ustawień — pole znika razem z ekranem,
    // więc rdzeń ma dostać „zamknięte” i liczyć czas bezczynności dalej.
    const onEditingChange = vi.fn();
    const { unmount } = render(
      <Postgame
        view={view}
        saveNote={vi.fn<(puuid: string, text: string) => Promise<NoteRecord>>()}
        deleteNote={vi.fn<(puuid: string) => Promise<boolean>>()}
        onDraftsChange={vi.fn()}
        onEditingChange={onEditingChange}
      />,
    );
    await userEvent.click(screen.getByTestId("note-add-p1"));
    expect(onEditingChange).toHaveBeenLastCalledWith(true);

    unmount();

    expect(onEditingChange).toHaveBeenLastCalledWith(false);
  });

  it("pokazuje kolumny, własną kartę bez pola notatki i ramki „Dodaj notatkę” zamiast pól", () => {
    setup();

    expect(screen.getByText("TwojNick#EUNE")).toBeInTheDocument();
    expect(screen.getByText("Ty")).toBeInTheDocument();
    expect(screen.getByText("25:00")).toBeInTheDocument();
    expect(screen.getByText("7/4/22")).toBeInTheDocument();
    // Zgłoszenie 9, pkt 14: znacznik mówi o wyniku drużyny gracza — sojusznicy (z użytkownikiem)
    // jak użytkownik, przeciwnicy odwrotnie; nie jeden wynik użytkownika na wszystkich kartach.
    expect(screen.getAllByText("Zwycięstwo")).toHaveLength(3);
    expect(screen.getAllByText("Porażka")).toHaveLength(1);
    expect(screen.getAllByText("2 mecze")).toHaveLength(2);
    expect(screen.getByText("1 mecz")).toBeInTheDocument();
    expect(screen.getAllByText("📝 1 wcześniejsza")).toHaveLength(2);
    // Gracz bez notatki ma przerywaną ramkę na miejscu edytora, a nie otwarte pole; gracz
    // z zapisaną notatką ma pole z tekstem i ołówkiem (złote jest tylko w trakcie edycji).
    expect(box("p1")).toHaveTextContent("Dodaj notatkę");
    expect(box("p2")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.getByText("📝 „Yasuo jak zawsze na froncie”")).toBeInTheDocument();
    expect(within(field("ja")).queryByTestId("note-add-ja")).toBeNull();
    const allies = document.querySelector(".col.with");
    const enemies = document.querySelector(".col.vs");
    expect(within(allies as HTMLElement).getByText("Gracz-p1#EUNE")).toBeInTheDocument();
    expect(within(enemies as HTMLElement).getByText("Gracz-e1#EUNE")).toBeInTheDocument();
  });

  it("kliknięcie ramki zastępuje ją edytorem i daje mu kursor", async () => {
    setup();
    expect(screen.queryByRole("textbox")).toBeNull();

    await userEvent.click(box("p2"));

    const editor = within(field("p2")).getByRole("textbox");
    expect(editor).toHaveFocus();
    expect(editor).toHaveAttribute("aria-label", "Notatka o graczu: Gracz-p2#EUNE");
    // Ramka ustępuje edytorowi; pozostałe ramki zostają.
    expect(screen.queryByTestId("note-add-p2")).toBeNull();
    expect(box("p1")).toBeInTheDocument();
  });

  it("w otwartym polu Zapisz staje się aktywny po wpisaniu tekstu; Enter zapisuje", async () => {
    const { saveNote } = setup();
    await userEvent.click(box("p1"));
    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeDisabled();
    expect(within(field("p1")).getByRole("button", { name: "Usuń" })).toBeEnabled();

    await userEvent.type(within(field("p1")).getByRole("textbox"), "W tej grze zaniósł");
    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeEnabled();
    await userEvent.keyboard("{Enter}");

    expect(saveNote).toHaveBeenCalledWith("p1", "W tej grze zaniósł");
    expect(await screen.findByText("📝 „W tej grze zaniósł”")).toBeInTheDocument();
  });

  it("Enter zapisuje i przechodzi do następnego gracza — także do zamkniętego pola", async () => {
    // Design §8.3: Enter zapisuje i przechodzi do następnego gracza. Przy jednym otwartym polu
    // następny gracz ma zamkniętą ramkę „Dodaj notatkę” — fokus trafia na jego przycisk.
    const { saveNote } = setup();
    await userEvent.click(box("p1"));
    await userEvent.type(within(field("p1")).getByRole("textbox"), "W tej grze zaniósł");

    await userEvent.keyboard("{Enter}");

    expect(saveNote).toHaveBeenCalledWith("p1", "W tej grze zaniósł");
    expect(await within(field("p1")).findByText("📝 „W tej grze zaniósł”")).toBeInTheDocument();
    expect(box("p2")).toHaveFocus();
  });

  it("Enter zapisuje i przechodzi do następnego otwartego pola", async () => {
    const { saveNote } = setup();
    await userEvent.click(box("p1"));
    await userEvent.click(box("p2"));
    await userEvent.click(within(field("p1")).getByRole("textbox"));

    await userEvent.type(within(field("p1")).getByRole("textbox"), "W tej grze zaniósł");
    await userEvent.keyboard("{Enter}");

    expect(saveNote).toHaveBeenCalledTimes(1);
    expect(within(field("p2")).getByRole("textbox")).toHaveFocus();
  });

  it("puste pole nie zapisuje się — Enter zamyka je i przechodzi do następnego gracza", async () => {
    const { saveNote } = setup();
    await userEvent.click(box("p1"));
    await userEvent.click(box("p2"));
    await userEvent.click(within(field("p1")).getByRole("textbox"));

    await userEvent.keyboard("{Enter}");

    expect(saveNote).not.toHaveBeenCalled();
    expect(box("p1")).toBeInTheDocument();
    expect(within(field("p2")).getByRole("textbox")).toHaveFocus();
  });

  it("Esc zamyka pole bez zapisu i porzuca tekst", async () => {
    const { saveNote } = setup();
    await userEvent.click(box("p1"));

    await userEvent.type(within(field("p1")).getByRole("textbox"), "scribble");
    await userEvent.keyboard("{Escape}");

    expect(saveNote).not.toHaveBeenCalled();
    // Ramka wraca, a porzucony tekst nie wraca z nią.
    expect(box("p1")).toBeInTheDocument();
    await userEvent.click(box("p1"));
    expect(within(field("p1")).getByRole("textbox")).toHaveValue("");
  });

  it("kosz przy nowym wpisie zamyka pole", async () => {
    const { saveNote, deleteNote } = setup();
    await userEvent.click(box("p1"));

    await userEvent.type(within(field("p1")).getByRole("textbox"), "chwilowy wpis");
    await userEvent.click(within(field("p1")).getByRole("button", { name: "Usuń" }));

    expect(saveNote).not.toHaveBeenCalled();
    expect(deleteNote).not.toHaveBeenCalled();
    expect(box("p1")).toBeInTheDocument();
  });

  it("Tab pomija pole i przechodzi do następnego gracza bez zapisywania; Shift+Tab wstecz", async () => {
    // Design §8.3: Tab pomija — przechodzi do następnego gracza, tekst zostaje w polu.
    const { saveNote } = setup();
    await userEvent.click(box("p1"));
    const first = within(field("p1")).getByRole("textbox");
    await userEvent.type(first, "tekst");

    await userEvent.tab();

    expect(saveNote).not.toHaveBeenCalled();
    expect(box("p2")).toHaveFocus();

    // Z otwartego pola drugiego gracza Shift+Tab wraca do poprzedniego gracza.
    await userEvent.click(box("p2"));
    const second = within(field("p2")).getByRole("textbox");
    second.focus();
    await userEvent.tab({ shift: true });
    expect(first).toHaveFocus();
  });

  it("po zamknięciu ostatniego pola fokus wraca na element, który je zastąpił", async () => {
    const { saveNote } = setup();
    // Ostatni gracz w kartach to przeciwnik e1 z zapisaną notatką (ostatnie pole, za nim nikogo).
    await userEvent.click(within(field("e1")).getByRole("button", { name: "Edytuj" }));
    const editing = within(field("e1")).getByRole("textbox");
    await userEvent.type(editing, "!");

    await userEvent.keyboard("{Enter}");

    expect(saveNote).toHaveBeenCalledTimes(1);
    expect(await within(field("e1")).findByRole("button", { name: "Edytuj" })).toHaveFocus();

    await userEvent.click(box("p2"));
    await userEvent.keyboard("{Escape}");
    expect(box("p2")).toHaveFocus();
  });

  it("nieudany zapis pokazuje komunikat i zostawia pole z tekstem", async () => {
    const { saveNote } = setup();
    saveNote.mockRejectedValueOnce("Baza jest zajęta");
    await userEvent.click(box("p1"));
    await userEvent.type(within(field("p1")).getByRole("textbox"), "tekst");

    await userEvent.click(within(field("p1")).getByRole("button", { name: "Zapisz" }));

    expect(await within(field("p1")).findByRole("alert")).toHaveTextContent("Baza jest zajęta");
    expect(within(field("p1")).getByRole("textbox")).toHaveValue("tekst");
  });

  it("po nieudanym usunięciu notatki komunikat znika po udanym ponowieniu", async () => {
    const { deleteNote } = setup();
    deleteNote.mockRejectedValueOnce("Baza jest zajęta");
    await userEvent.click(within(field("e1")).getByRole("button", { name: "Edytuj" }));
    await userEvent.click(within(field("e1")).getByRole("button", { name: "Usuń" }));
    expect(await within(field("e1")).findByRole("alert")).toHaveTextContent("Baza jest zajęta");

    await userEvent.click(within(field("e1")).getByRole("button", { name: "Usuń" }));

    await waitFor(() => expect(within(field("e1")).queryByRole("alert")).toBeNull());
    expect(within(field("e1")).getByRole("button", { name: /Dodaj notatkę/ })).toBeInTheDocument();
  });

  it("szkice przekazane z App wracają do pól po ponownym otwarciu ekranu", async () => {
    // Poprawka 0.2.4: nieudany zapis zostaje w App i wraca jako initialDrafts.
    const onDraftsChange = vi.fn();
    const saveNote = vi.fn(async (puuid: string, text: string): Promise<NoteRecord> => ({
      id: 9,
      puuid,
      gameId: 3,
      text,
      createdAtMs: 1,
      updatedAtMs: 2,
    }));
    render(
      <Postgame
        view={view}
        saveNote={saveNote}
        deleteNote={vi.fn(async () => true)}
        onDraftsChange={onDraftsChange}
        initialDrafts={new Map([["p1", "szkic z poprzedniej próby"]])}
      />,
    );

    const calls = onDraftsChange.mock.calls;
    expect((calls[calls.length - 1]?.[0] as Map<string, string>).get("p1")).toBe(
      "szkic z poprzedniej próby",
    );

    await userEvent.click(box("p1"));
    expect(within(field("p1")).getByRole("textbox")).toHaveValue("szkic z poprzedniej próby");
    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeEnabled();
  });

  it("zapisana notatka: edycja w złotym polu, kosz ją usuwa", async () => {
    const { saveNote, deleteNote } = setup();

    await userEvent.click(within(field("e1")).getByRole("button", { name: "Edytuj" }));
    const editing = within(field("e1")).getByRole("textbox");
    expect(editing).toHaveValue("Yasuo jak zawsze na froncie");
    expect(field("e1").querySelector(".field")).toHaveClass("edit");

    await userEvent.click(within(field("e1")).getByRole("button", { name: "Usuń" }));

    expect(deleteNote).toHaveBeenCalledWith("e1");
    expect(saveNote).not.toHaveBeenCalled();
    // Po usunięciu notatki na jej miejscu jest ramka „Dodaj notatkę”.
    expect(await within(field("e1")).findByRole("button", { name: /Dodaj notatkę/ })).toBeInTheDocument();
  });

  it("Tab przechodzi do pola następnego otwartego gracza", async () => {
    setup();
    await userEvent.click(box("p1"));
    await userEvent.click(box("p2"));
    await userEvent.click(within(field("p1")).getByRole("textbox"));

    await userEvent.keyboard("{Tab}");

    expect(within(field("p2")).getByRole("textbox")).toHaveFocus();
  });

  it("bez statystyk pokazuje myślniki zamiast liczb", () => {
    // Szkielet: rdzeń nie zna wyniku ani statystyk nikogo — także użytkownika.
    const skeleton: PostgameView = {
      ...view,
      ownerWin: null,
      durationS: null,
      me: { ...view.me, kills: null, deaths: null, assists: null, win: null },
      players: view.players.map((player) => ({
        ...player,
        kills: null,
        deaths: null,
        assists: null,
        win: null,
        matchesAfter: 0,
        note: null,
      })),
    };
    setup(skeleton);

    // Każda z czterech kart: wynik, K/D/A i trzecie pole — 12 myślników.
    expect(screen.getAllByText("—")).toHaveLength(12);
    expect(screen.queryByText("Zwycięstwo")).toBeNull();
    expect(screen.queryByText("Porażka")).toBeNull();
  });

  it("zmiany w polach są zgłaszane nadrzędnemu widokowi", async () => {
    const { onDraftsChange } = setup();
    await userEvent.click(box("p1"));

    await userEvent.type(within(field("p1")).getByRole("textbox"), "ab");

    const calls = onDraftsChange.mock.calls;
    const last = calls[calls.length - 1]?.[0] as Map<string, string>;
    expect(last.get("p1")).toBe("ab");
  });
});
