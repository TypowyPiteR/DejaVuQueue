import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { NoteRecord, PostgamePlayer, PostgameView } from "../types";
import { Postgame } from "./Postgame";

const note: NoteRecord = {
  id: 4,
  puuid: "e1",
  gameId: 3,
  text: "Yasuo jak zawsze na froncie",
  createdAtMs: 1,
  updatedAtMs: 2,
};

function player(puuid: string, isAlly: boolean, extra: Partial<PostgamePlayer> = {}): PostgamePlayer {
  return {
    puuid,
    gameName: `Gracz-${puuid}`,
    tagLine: "EUNE",
    championId: 4,
    isAlly,
    kills: 10,
    deaths: 4,
    assists: 2,
    matchesAfter: 2,
    note: null,
    olderNotesCount: 0,
    ...extra,
  };
}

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

describe("Postgame", () => {
  it("pokazuje kolumny, własną kartę bez pola notatki i pola graczy bez notatki", () => {
    setup();

    expect(screen.getByText("TwojNick#EUNE")).toBeInTheDocument();
    expect(screen.getByText("Ty")).toBeInTheDocument();
    expect(screen.getByText("25:00")).toBeInTheDocument();
    expect(screen.getByText("7/4/22")).toBeInTheDocument();
    expect(screen.getAllByText("Zwycięstwo").length).toBeGreaterThanOrEqual(4);
    expect(screen.getAllByText("2 mecze")).toHaveLength(2);
    expect(screen.getByText("1 mecz")).toBeInTheDocument();
    expect(screen.getAllByText("📝 1 wcześniejsza")).toHaveLength(2);
    // Gracze bez notatki mają pola; gracz z zapisaną notatkę ma złote pole z tekstem.
    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")).toHaveLength(2);
    expect(screen.getByText("📝 „Yasuo jak zawsze na froncie”")).toBeInTheDocument();
    expect(within(field("ja")).queryByRole("textbox")).toBeNull();
    const allies = document.querySelector(".col.with");
    const enemies = document.querySelector(".col.vs");
    expect(within(allies as HTMLElement).getByText("Gracz-p1#EUNE")).toBeInTheDocument();
    expect(within(enemies as HTMLElement).getByText("Gracz-e1#EUNE")).toBeInTheDocument();
  });

  it("kursor od razu jest w pierwszym polu", () => {
    setup();

    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0]).toHaveFocus();
  });

  it("przyciski są zawsze widoczne; Zapisz staje się aktywny po wpisaniu tekstu; Enter zapisuje i przechodzi dalej", async () => {
    const { saveNote } = setup();
    const first = screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0];
    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeDisabled();
    expect(within(field("p1")).getByRole("button", { name: "Usuń" })).toBeEnabled();

    await userEvent.type(first, "W tej grze zaniósł");

    expect(within(field("p1")).getByRole("button", { name: "Zapisz" })).toBeInTheDocument();
    await userEvent.keyboard("{Enter}");

    expect(saveNote).toHaveBeenCalledWith("p1", "W tej grze zaniósł");
    expect(await screen.findByText("📝 „W tej grze zaniósł”")).toBeInTheDocument();
    // Następne pole (p2) dostaje fokus.
    expect(screen.getByPlaceholderText("Dodaj notatkę do tego meczu")).toHaveFocus();
  });

  it("puste pole nie zapisuje się — Enter przechodzi dalej", async () => {
    const { saveNote } = setup();

    await userEvent.keyboard("{Enter}");

    expect(saveNote).not.toHaveBeenCalled();
    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[1]).toHaveFocus();
  });

  it("Esc zamyka pole bez zapisu i porzuca tekst", async () => {
    const { saveNote } = setup();

    await userEvent.type(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0], "scribble");
    await userEvent.keyboard("{Escape}");

    expect(saveNote).not.toHaveBeenCalled();
    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0]).toHaveValue("");
  });

  it("kosz przy nowym wpisie czyści pole", async () => {
    const { saveNote, deleteNote } = setup();

    await userEvent.type(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0], "chwilowy wpis");
    await userEvent.click(within(field("p1")).getByRole("button", { name: "Usuń" }));

    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0]).toHaveValue("");
    expect(saveNote).not.toHaveBeenCalled();
    expect(deleteNote).not.toHaveBeenCalled();
  });

  it("zapisana notatka: edycja w złotym polu, kosz ją usuwa", async () => {
    const { saveNote, deleteNote } = setup();

    await userEvent.click(within(field("e1")).getByRole("button", { name: "Edytuj" }));
    const editing = within(field("e1")).getByRole("textbox");
    expect(editing).toHaveValue("Yasuo jak zawsze na froncie");
    expect(field("e1").querySelector(".field")).toHaveClass("edit");

    await userEvent.click(within(field("e1")).getByRole("button", { name: "Usuń" }));

    expect(deleteNote).toHaveBeenCalledWith("e1");
    expect(await within(field("e1")).findByRole("textbox")).toHaveValue("");
    expect(saveNote).not.toHaveBeenCalled();
  });

  it("Tab przechodzi do pola następnego gracza", async () => {
    setup();

    await userEvent.keyboard("{Tab}");

    expect(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[1]).toHaveFocus();
  });

  it("bez statystyk pokazuje myślniki zamiast liczb", () => {
    const skeleton: PostgameView = {
      ...view,
      ownerWin: null,
      durationS: null,
      players: view.players.map((player) => ({ ...player, kills: null, deaths: null, assists: null, matchesAfter: 0, note: null })),
    };
    setup(skeleton);

    expect(screen.getAllByText("—").length).toBeGreaterThanOrEqual(9);
    expect(screen.queryByText("Zwycięstwo")).toBeNull();
  });

  it("zmiany w polach są zgłaszane nadrzędnemu widokowi", async () => {
    const { onDraftsChange } = setup();

    await userEvent.type(screen.getAllByPlaceholderText("Dodaj notatkę do tego meczu")[0], "ab");

    const calls = onDraftsChange.mock.calls;
    const last = calls[calls.length - 1]?.[0] as Map<string, string>;
    expect(last.get("p1")).toBe("ab");
  });
});
