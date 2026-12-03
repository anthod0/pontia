export const localeInfo = {
  en: { prefix: "", name: "English", og: "en_US" },
  "zh-Hans": { prefix: "zh", name: "简体中文", og: "zh_CN" },
  ja: { prefix: "ja", name: "日本語", og: "ja_JP" },
  "pt-BR": { prefix: "pt-br", name: "Português", og: "pt_BR" },
} as const;

export const apiRoots = Object.values(localeInfo).map(({ prefix }) =>
  prefix ? `/${prefix}/api` : "/api",
);

export function apiRoot(pathname: string) {
  return apiRoots.find((root) => pathname === root || pathname.startsWith(`${root}/`));
}

/** Pages that exist only in English and keep the same URL in every locale. */
export const englishOnlyPages = ["/privacy", "/terms"] as const;

export const languageCookie = { name: "lang", maxAge: 60 * 60 * 24 * 365 } as const;
