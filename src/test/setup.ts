import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// Vitest bez globali: sami sprzątamy DOM po każdym teście.
afterEach(() => cleanup());
