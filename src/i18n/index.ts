// Tłumaczenia interfejsu: `i18next` z zasobami z plików pl.json i en.json (część `ui`;
// część `core` czyta rdzeń). Język ustala aplikacja przy starcie i w ustawieniach.
// Konwencje: klucze zagnieżdżone jak ekrany (`topbar.history`), wstawianie `{{nazwa}}`,
// odmiana przez końcówki `_one`, `_few`, `_many`, `_other` i parametr `count`.

import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import en from "./en.json";
import pl from "./pl.json";

export type Lang = "pl" | "en";

const resources = { pl: { translation: pl.ui }, en: { translation: en.ui } } as const;

// Klucze są nietypowane: typowanie biblioteki zna tylko końcówkę „_plural”, a polska odmiana
// wymaga „_one / _few / _many / _other”. Poprawność kluczy sprawdza `src/i18n/i18n.test.ts`
// (skrypt `scripts/i18n-sync.mjs`), który porównuje kod z oboma plikami językowymi.

// Zasoby są w programie, więc inicjalizacja jest synchroniczna: pierwszy rysunek ma już teksty.
void i18next.use(initReactI18next).init({
  resources,
  lng: "pl",
  fallbackLng: "pl",
  initAsync: false,
  interpolation: { escapeValue: false },
});

/** Ustawia język interfejsu i język dokumentu (czytniki ekranu, sprawdzanie pisowni). */
export async function applyLanguage(lang: Lang): Promise<void> {
  await i18next.changeLanguage(lang);
  document.documentElement.lang = lang;
}

export default i18next;
