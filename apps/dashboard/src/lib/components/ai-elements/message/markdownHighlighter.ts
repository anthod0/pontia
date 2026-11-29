import {
  createHighlighterCoreSync,
  type LanguageRegistration,
  type ThemeRegistrationAny,
} from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";
import bash from "shiki/langs/bash.mjs";
import c from "shiki/langs/c.mjs";
import cpp from "shiki/langs/cpp.mjs";
import css from "shiki/langs/css.mjs";
import go from "shiki/langs/go.mjs";
import html from "shiki/langs/html.mjs";
import java from "shiki/langs/java.mjs";
import javascript from "shiki/langs/javascript.mjs";
import json from "shiki/langs/json.mjs";
import jsx from "shiki/langs/jsx.mjs";
import markdown from "shiki/langs/markdown.mjs";
import python from "shiki/langs/python.mjs";
import ruby from "shiki/langs/ruby.mjs";
import rust from "shiki/langs/rust.mjs";
import sql from "shiki/langs/sql.mjs";
import svelte from "shiki/langs/svelte.mjs";
import toml from "shiki/langs/toml.mjs";
import tsx from "shiki/langs/tsx.mjs";
import typescript from "shiki/langs/typescript.mjs";
import xml from "shiki/langs/xml.mjs";
import yaml from "shiki/langs/yaml.mjs";
import gruvboxDark from "shiki/themes/gruvbox-dark-soft.mjs";
import gruvboxLight from "shiki/themes/gruvbox-light-soft.mjs";

const lightTheme = "gruvbox-light-soft";
const darkTheme = "pontia-dark";

// Gruvbox's dim variants are intended for an editor canvas. Raise the few colors that do not
// remain readable when code is rendered over Dashboard surfaces and diff backgrounds.
const darkForegrounds = new Map([
  ["#cc241d", "#ff6b5b"],
  ["#458588", "#83a598"],
  ["#b16286", "#d3869b"],
  ["#d65d0e", "#fe8019"],
  ["#928374", "#a89984"],
  ["#fb4934", "#ff6b5b"],
  ["#689d6a", "#8ec07c"],
  ["#98971a", "#b8bb26"],
]);

const accessibleGruvboxDark = {
  ...gruvboxDark,
  name: darkTheme,
  tokenColors: gruvboxDark.tokenColors?.map((rule) => {
    const foreground = rule.settings.foreground;
    const replacement = foreground && darkForegrounds.get(foreground.toLowerCase());
    return replacement
      ? { ...rule, settings: { ...rule.settings, foreground: replacement } }
      : rule;
  }),
  semanticTokenColors: Object.fromEntries(
    Object.entries(gruvboxDark.semanticTokenColors ?? {}).map(([scope, foreground]) => [
      scope,
      darkForegrounds.get(foreground.toLowerCase()) ?? foreground,
    ]),
  ),
};

const highlighter = createHighlighterCoreSync({
  engine: createJavaScriptRegexEngine(),
  langs: [
    bash,
    c,
    cpp,
    css,
    go,
    html,
    java,
    javascript,
    json,
    jsx,
    markdown,
    python,
    ruby,
    rust,
    sql,
    svelte,
    toml,
    tsx,
    typescript,
    xml,
    yaml,
  ] as unknown as LanguageRegistration[],
  themes: [gruvboxLight, accessibleGruvboxDark] as unknown as ThemeRegistrationAny[],
});

const loadedLanguages = new Set(highlighter.getLoadedLanguages());

export function highlightMarkdownCode(code: string, language: string): string {
  const normalizedLanguage = language.trim().toLowerCase();
  if (!normalizedLanguage || !loadedLanguages.has(normalizedLanguage)) return fallbackCode(code);

  try {
    return highlighter.codeToHtml(code, {
      lang: normalizedLanguage,
      // Both themes are emitted inline; app.css switches to the dark colors under `.dark`.
      themes: { light: lightTheme, dark: darkTheme },
    });
  } catch {
    return fallbackCode(code);
  }
}

/**
 * Highlights code and returns one HTML string per line, or null when the language is not
 * loaded. Each line holds only token spans; place them inside a `.shiki` element so the dark
 * theme applies.
 */
export function highlightCodeLines(code: string, language: string): string[] | null {
  const normalizedLanguage = language.trim().toLowerCase();
  if (!normalizedLanguage || !loadedLanguages.has(normalizedLanguage)) return null;
  try {
    const { tokens } = highlighter.codeToTokens(code, {
      lang: normalizedLanguage,
      themes: { light: lightTheme, dark: darkTheme },
    });
    return tokens.map((line) =>
      line
        .map((token) => {
          const style = Object.entries(token.htmlStyle ?? {})
            .map(([property, value]) => `${property}:${value}`)
            .join(";");
          return `<span style="${escapeHtml(style)}">${escapeHtml(token.content)}</span>`;
        })
        .join(""),
    );
  } catch {
    return null;
  }
}

function fallbackCode(code: string): string {
  return `<pre class="shiki shiki-fallback"><code>${escapeHtml(code)}</code></pre>`;
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}
