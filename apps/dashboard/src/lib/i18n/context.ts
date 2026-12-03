import { getContext, setContext } from "svelte";
import { derived } from "svelte/store";
import { format } from "svelte-i18n";
import { t, type Translator } from "./index";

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
