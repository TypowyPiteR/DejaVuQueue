import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// Most do rdzenia (Tauri) zamieniony na atrapę — testy nie dotykają aplikacji.
vi.mock("../api", () => ({
  api: {
    assetUrl: vi.fn(async (): Promise<string> => {
      throw new Error("brak klienta League");
    }),
    championNames: vi.fn(async () => new Map<number, string>()),
    itemMeta: vi.fn(async () => null),
  },
}));

// Vitest bez globali: sami sprzątamy DOM po każdym teście.
afterEach(() => cleanup());
