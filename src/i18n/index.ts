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

declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: "translation";
    resources: typeof resources;
  }
}

// Zasoby są w programie, więc inicjalizacja jest synchroniczna: pierwszy rysunek ma już teksty.
void i18next.use(initReactI18next).init({
  resources,
  lng: "pl",
  fallbackLng: "pl",
  initAsync: false,
  interpolation: { escapeValue: false },
});

export default i18next;
