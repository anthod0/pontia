import { getContext, hasContext, setContext } from "svelte";
import { derived, readable } from "svelte/store";
import { format } from "svelte-i18n";
import { currentLocale, t, type Locale, type Translator } from "./index";

const key = Symbol("component translator");

const english = derived(
  format,
  ($format): Translator =>
    (message, values) =>
      $format(message, { locale: "en", values }),
);

export function provideEnglish() {
  setContext(key, english);
}

export function useTranslator(): typeof t {
  return getContext<typeof t | undefined>(key) ?? t;
}

export function useLocale() {
  return hasContext(key) ? readable<Locale>("en") : currentLocale;
}
