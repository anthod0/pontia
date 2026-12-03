import { apiRoots, englishOnlyPages, localeInfo } from "../src/lib/locales";

const translated = Object.entries(localeInfo).filter(([, { prefix }]) => prefix);
const englishOnly = `/:page(${englishOnlyPages.map((page) => page.slice(1)).join("|")})`;

export default {
  outdir: "./src/lib/paraglide",
  outputStructure: "message-modules",
  strategy: ["url", "baseLocale"],
  urlPatterns: [
    {
      pattern: "/",
      localized: [["en", "/"], ...translated.map(([locale, { prefix }]) => [locale, `/${prefix}`])],
    },
    {
      pattern: englishOnly,
      localized: [["en", englishOnly], ...translated.map(([locale]) => [locale, englishOnly])],
    },
    ...apiRoots.map((root) => {
      const pattern = `${root}/:path(.*)?`;
      return { pattern, localized: Object.keys(localeInfo).map((locale) => [locale, pattern]) };
    }),
    {
      pattern: "/:path(.*)?",
      localized: [
        ...translated.map(([locale, { prefix }]) => [locale, `/${prefix}/:path(.*)?`]),
        ["en", "/:path(.*)?"],
      ],
    },
  ],
};
