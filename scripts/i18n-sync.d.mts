export type SourceKind = "ts" | "rs";

/** Polskie litery — ich obecność w literale interfejsu oznacza tekst poza plikiem tłumaczeń. */
export const POLISH: RegExp;

export interface Source {
  kind: SourceKind;
  /** Ścieżka względem korzenia repozytorium z ukośnikami. */
  path: string;
  text: string;
}

export interface HardcodedText {
  file: string;
  line: number;
  text: string;
}

export interface Report {
  /** Klucze użyte w kodzie albo zdefiniowane w jednym języku, a nieobecne w drugim. */
  missing: string[];
  /** Klucze zdefiniowane, ale nieużyte w kodzie. */
  unused: string[];
  /** Klucze z wartością "TODO" albo pustą. */
  todo: string[];
  /** Klucze z odmianą, którym brakuje którejś formy w którymś języku. */
  pluralGaps: string[];
  hardcoded: HardcodedText[];
}

export function baseKey(key: string): string;
export function flattenKeys(object: unknown, prefix?: string): Map<string, string>;
export function withMissing(object: unknown, keys: string[], value: string): unknown;
export function usedKeys(sources: Source[]): Set<string>;
export function hardcodedPolish(path: string, text: string): Array<{ line: number; text: string }>;
/**
 * Polskie teksty zapisane na stałe w pliku Rust, poza komentarzami, modułem testów, danymi demo
 * i komunikatami diagnostycznymi.
 */
export function hardcodedPolishRust(path: string, text: string): Array<{ line: number; text: string }>;
export function listSources(root?: string): Source[];
export function analyse(options: {
  pl: unknown;
  en: unknown;
  sources: Source[];
  /** Pliki interfejsu jeszcze nieprzeniesione do tłumaczeń (ścieżki jak w `Source.path`). */
  pending: ReadonlySet<string>;
}): Report;
