import { describe, expect, it } from "vitest";
import i18n from "../i18n";
import { message } from "./errors";

describe("message", () => {
  it("zwraca komunikat Error i gotowy łańcuch z rdzenia", () => {
    expect(message(new Error("Nie ma klienta"))).toBe("Nie ma klienta");
    expect(message("Nie znaleziono gracza")).toBe("Nie znaleziono gracza");
  });

  it("dla pustego tekstu, null, obiektów, cyklicznych i BigInt daje wspólny komunikat bez rzucania", () => {
    const cyclic: { self?: unknown } = {};
    cyclic.self = cyclic;

    const cases: unknown[] = [
      null,
      undefined,
      "",
      "   ",
      new Error(""),
      {},
      { message: "surowe" },
      [1, 2, 3],
      cyclic,
      10n,
      42,
      true,
    ];
    for (const error of cases) {
      expect(() => message(error)).not.toThrow();
      expect(message(error)).toBe(i18n.t("common.unknownError"));
    }
  });

  it("obiekt z rzucającym getterem message też nie wywraca obsługi błędu", () => {
    const hostile = new Error("x");
    Object.defineProperty(hostile, "message", {
      get() {
        throw new Error("getter");
      },
    });
    expect(message(hostile)).toBe(i18n.t("common.unknownError"));
  });
});
