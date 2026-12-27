// tinyasr and tinylid, Copyright (c) 2026 dkaraush, GPL-3.0-or-later.
// Adapted from https://github.com/dkaraush/tinyasr/tree/39021c5/web
const upstream = "https://raw.githubusercontent.com/dkaraush/tinyasr/";
const root = upstream + "39021c5372df3d311c9968583c60331e03ab097b/";

function asset(path: string, bytes: number, hash: string, languages = "") {
  return {
    url: root + path,
    key: upstream + hash + "/" + path,
    bytes,
    hash,
    languages: languages ? languages.split(" ") : [],
  };
}
export type Asset = ReturnType<typeof asset>;
export const baseAssets = [
  asset("web/tinyasr.wasm", 885977, "_q9nT4W2b_gCQzl_PBDxA9Xu-S_64ndJBgHqRa8usOc="),
  asset("models/tinylid.bin.gz", 3878012, "PFqE6O8hyCRfB6n-Hz6iwL8TZrKi237MJmaNSR7Pjnk="),
  asset("models/silero_vad.onnx.gz", 1936861, "T0_QlPfQWoUtA3xcGQyR_SwLhwR_T3iNpjrXMi5_vBM="),
  asset("models/tinypar.tpar.gz", 714848, "6LNSErQ_1nPef9hs7YE_5EorEmEypSscOU0ifgSRf0w="),
];
export const packs = [
  asset(
    "models/en-ru-uk.tzf.gz",
    33400935,
    "UhXU5skLnBGfEmeGLYODO6W26pwoxd9Ovv5CZeJvL1M=",
    "en ru uk",
  ),
  asset(
    "models/en-es-it-pt.tzf.gz",
    32201841,
    "fy3Pzxar0HZ2kpGv9TivpIrghpfB7Gm5DHuYlvKLLiA=",
    "es it pt",
  ),
  asset("models/uz.tzf.gz", 34192850, "UlaW-zCjXKWttWFfrsVVU_RRucKqVAGzP6Fb7CroM7Y=", "uz"),
  asset("models/fa.tzf.gz", 35815700, "qux5ixdSyskgcKIfdq3h61dz0RiZA0UAb5KJGXioFRQ=", "fa"),
  asset("models/en-km.tzf.gz", 30127841, "PJZ-z4UgjvhZ-GEAhN8wa4RPAagvByrtoUE_lgd01ZA=", "km"),
  asset("models/ar.tzf.gz", 31288207, "X-Hq0HfeWMOtiZucqPJb9keXhyyo-KOA1BqO2Sfoy7Q=", "ar"),
  asset("models/id-ms.tzf.gz", 31307751, "YYLEJyJsesWekmkPuGzehBTrqOy0GvHQSL-xnQ5VJ1Y=", "id ms"),
  asset("models/fr-de.tzf.gz", 32274593, "utgkUDriJQq6uQBONuhjdG5UAgngEgCiKUMU4YWmsiY=", "fr de"),
  asset("models/zh.tzf.gz", 37248441, "XDgdq27TiKxIXJV4NeP-DWftrr8AyYFjsGZtq6tHjuo=", "zh"),
  asset("models/tr-az.tzf.gz", 31313514, "hBILRkn6TQ1EiI7xSdA8rJ5M39iV090Xc58HzGPIX2c=", "tr az"),
  asset(
    "models/hi-mr-ur.tzf.gz",
    31845599,
    "X1NzUXF7F3BGKp1bXAc-Aqj4YbdhCvz1F_e3Enz_OEA=",
    "hi mr ur",
  ),
  asset(
    "models/pl-cs-sk.tzf.gz",
    31813790,
    "VxVQuVnlIU3j2EJtt1zxCO2mO7UyeVIAwy8IOPu5GEk=",
    "pl cs sk",
  ),
  asset(
    "models/bg-sr-hr-bs-sl-mk.tzf.gz",
    36792926,
    "Yzr6XODV-Dlb80DEDXQTXoxojpA516KbLzeTzrH-Vak=",
    "bg sr hr bs sl mk",
  ),
  asset("models/ko.tzf.gz", 37771646, "kGKFAs64iw0G99R6DQHyosW-f_XflABQyKWINzlqJPA=", "ko"),
  asset("models/vi.tzf.gz", 36794081, "MYHdXiOCxEf7CeIEuQ3UP1z5PUTasy7iC7KxYs7hObs=", "vi"),
  asset(
    "models/nl-sv-no-da-is-af.tzf.gz",
    38278216,
    "85U-E7mGBxwR_DM65tnKlz_Apn6TZPtSA-SscILo0jQ=",
    "nl sv no da is af",
  ),
  asset("models/ja.tzf.gz", 38764152, "pFrpzu_YNfRFEpGG0wUWLuQKLHYDssi9di5KUcuzA9c=", "ja"),
  asset("models/he.tzf.gz", 37799563, "3NqCTRN8aQgWeWgDr238yquCvrOh2Th-RGgDsSqi02U=", "he"),
  asset("models/kk-ky.tzf.gz", 37766871, "jOvynC8Sj7vu1GqTaB9HMD3IDQQYpyNnG6Vv4sLaHwY=", "kk ky"),
  asset("models/th-lo.tzf.gz", 36804890, "64RUgiRotda4SEbNUa2SsXFCeNQ1zvuBj4tD3miRblw=", "th lo"),
  asset("models/my.tzf.gz", 35838550, "0N7se4x0Xl9mQkw7mOdF0wCwxfiBNyoEAhbfy9_9p84=", "my"),
  asset(
    "models/gu-bn-pa-si-or-as.tzf.gz",
    38290793,
    "UZn7iYHtAZcx17qhsHgENgeBS5wQ7nbw73QaRYPZyD0=",
    "gu pa si or as",
  ),
  asset(
    "models/ta-te-kn-ml.tzf.gz",
    38749394,
    "ZQpgLDjDRy8O3HrteUGfoFncG4iH3C5J4jM1A63QSFM=",
    "ta te kn ml",
  ),
  asset(
    "models/hu-fi-et.tzf.gz",
    37774766,
    "GpdIqJIG4d0NNBEdNunCbmzoERjaklgodgGtyq68o1M=",
    "hu fi et",
  ),
  asset("models/ro-sq.tzf.gz", 36809390, "Pe0eeiMwzzjrq78VIdkPkatvPDL78BvgCZEPwZBUbZE=", "ro sq"),
  asset("models/el.tzf.gz", 35845004, "0_hnLBkI0rzDTJLuM7MuqJ3uoMDpRVm5I9W0p_PMI2E=", "el"),
  asset("models/ka-hy.tzf.gz", 36813389, "KJd-qPTa40lo4byPcX3Iw0dz_brZflmRxPo2niLl1zs=", "ka hy"),
  asset("models/yue.tzf.gz", 39728127, "jnzOWu1cVGkwJZu38OtQc7chlMKkA3dbWzDgDDL-wp4=", "yue"),
  asset("models/lt-lv.tzf.gz", 36807639, "kI2DPienconCD_EUuVZ-RYNtM-t7ea8DffZJkGt9aZE=", "lt lv"),
  asset("models/ku.tzf.gz", 36787172, "kDbK0ZkUu9725X51Yyw5e_6oo4-iwkesBwmN63PksEo=", "ku"),
  asset("models/tt-ba.tzf.gz", 37754690, "7xFftTeKLf7UdQTDk4P7ZKV1Yf3EFwROFzKilZt_63w=", "tt ba"),
  asset("models/mn.tzf.gz", 36715471, "StDAdKSZby594nqWUEtZZ_tT3CGLHHAcfHs02H9Q8pU=", "mn"),
  asset("models/tg.tzf.gz", 36742404, "M-rzN7FcmGc2BuiGW-BqpYR8MprtFv1iOsgM30ZZJ4U=", "tg"),
  asset("models/tk.tzf.gz", 36778359, "F8igP5L2qA89IFNv6oG2hbj-gB97IibHZ88PJ_snyWc=", "tk"),
  asset("models/am.tzf.gz", 36730123, "Uadbbfi9wbHSIAFcWphJSZ3-Y7jhxZt-nU-ld39ruCc=", "am"),
  asset("models/be.tzf.gz", 36771925, "VQx1ouZ_fZqPmilKMNF06j1OaCMDXOeQVYHwNMQG90Q=", "be"),
  asset("models/bn.tzf.gz", 35834382, "rPZ2zfM7lwcvgyJKWvevEF8aTYbX5Ei2pK_F04fLp5E=", "bn"),
];

export function packFor(language: string) {
  const aliases: Record<string, string> = { nb: "no", nn: "no", kmr: "ku", ckb: "ku" };
  return packs.find((pack) => pack.languages.includes(aliases[language] ?? language));
}

export function sessionCode(language: string, locale: string) {
  if (language === "zh") return /^zh-(Hant|TW|HK|MO)/i.test(locale) ? "zh-Hant" : "zh-Hans";
  if (language === "uz") return /^uz-Cyrl/i.test(locale) ? "uz-Cyrl" : "uz-Latn";
  if (language === "sr" && /^sr-Latn/i.test(locale)) return "sr_latn";
  if (language === "nn") return "no-Nynorsk";
  if (language === "no" || language === "nb") return "no-Bokmål";
  if (language === "ckb") return "ku-Sorani";
  if (language === "ku" || language === "kmr") return "ku-Kurmanji";
  return language;
}
