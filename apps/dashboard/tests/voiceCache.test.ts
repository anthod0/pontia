import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  initialLanguage,
  listVoiceModels,
  rememberLanguage,
  markUsed,
  clearVoiceModels,
  deleteVoicePack,
  loadAsset,
} from "../src/lib/voice/cache";
import { baseAssets, packFor, packs, sessionCode } from "../src/lib/voice/models";

const stored = new Map<string, Response>();
const preferences = new Map<string, string>();
const network = vi.fn();
const en = packFor("en")!,
  zh = packFor("zh")!;
beforeEach(() => {
  stored.clear();
  preferences.clear();
  network.mockReset();
  vi.stubGlobal("crypto", webcrypto);
  vi.stubGlobal("fetch", network);
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => preferences.get(key) ?? null,
    setItem: preferences.set.bind(preferences),
    removeItem: preferences.delete.bind(preferences),
  });
  vi.stubGlobal("caches", {
    open: async (name: string) => {
      expect(name).toBe("pontia-voice");
      return {
        keys: async () => Array.from(stored.keys(), (url) => ({ url })),
        match: async (key: string) => stored.get(key)?.clone(),
        put: async (key: string, response: Response) => stored.set(key, response),
        delete: async (key: string) => stored.delete(key),
      };
    },
    delete: async (name: string) => {
      expect(name).toBe("pontia-voice");
      stored.clear();
    },
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("downloads all voice assets from the pinned Pontia mirror", () => {
  const root = "https://get.pontia.dev/asr/tinyasr/39021c5372df3d311c9968583c60331e03ab097b/";
  expect(baseAssets.map((file) => file.url)).toEqual([
    root + "web/tinyasr.wasm",
    root + "models/tinylid.bin.gz",
    root + "models/silero_vad.onnx.gz",
    root + "models/tinypar.tpar.gz",
  ]);
  for (const pack of packs) {
    expect(pack.url.startsWith(root + "models/")).toBe(true);
    expect(pack.url.endsWith(".tzf.gz")).toBe(true);
  }
});

it("uses the last confirmed language, browser locale and English in priority order", () => {
  expect(initialLanguage("zh-HK")).toBe("zh");
  expect(initialLanguage("xx-ZZ")).toBe("en");
  rememberLanguage("uk");
  expect(initialLanguage("zh-TW")).toBe("uk");
  expect(packFor("uk")).toBe(en);
  expect(sessionCode("zh", "zh-TW")).toBe("zh-Hant");
  expect(sessionCode("zh", "zh-HK")).toBe("zh-Hant");
  expect(sessionCode("zh", "zh-CN")).toBe("zh-Hans");
  expect(sessionCode("nn", "nn-NO")).toBe("no-Nynorsk");
});

it("downloads once on demand, checks bytes and reads the persistent cache offline", async () => {
  const file = { ...baseAssets[0], bytes: 3, hash: "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0=" };
  const signal = new AbortController().signal;
  const progress = vi.fn();
  expect((await listVoiceModels()).totalBytes).toBe(0);
  expect(network).not.toHaveBeenCalled();
  network.mockResolvedValueOnce(new Response("abc"));
  const bytes = await loadAsset(file, signal, progress);
  expect(progress.mock.calls).toEqual([[0], [3]]);
  progress.mockClear();
  expect(await loadAsset(file, signal, progress)).toEqual(bytes);
  expect(progress).not.toHaveBeenCalled();
  expect(network).toHaveBeenCalledTimes(1);
});

it("never caches corrupt, failed or aborted downloads", async () => {
  const controller = new AbortController();
  const load = () => loadAsset({ ...en, bytes: 3 }, controller.signal, vi.fn());
  network
    .mockResolvedValueOnce(new Response("abc"))
    .mockResolvedValueOnce(new Response(null, { status: 503 }));
  await expect(load()).rejects.toThrow("Invalid voice asset");
  await expect(load()).rejects.toThrow("503");
  controller.abort();
  await expect(load()).rejects.toThrow();
  expect(stored.size).toBe(0);
  expect(network).toHaveBeenCalledTimes(2);
});

it("reports partial base downloads and keeps the engine after deleting the last shared pack", async () => {
  stored.set(baseAssets[0].key, new Response());
  expect(await listVoiceModels()).toMatchObject({
    baseReady: false,
    totalBytes: baseAssets[0].bytes,
  });
  for (const item of [...baseAssets, en, zh]) stored.set(item.key, new Response());
  vi.spyOn(Date, "now").mockReturnValueOnce(1).mockReturnValueOnce(2);
  markUsed("ru");
  markUsed("zh");
  const baseBytes = baseAssets.reduce((n, file) => n + file.bytes, 0);
  const list = await listVoiceModels();
  expect(list.languages.map((pack) => pack.key)).toEqual([zh.key, en.key]);
  expect(list.totalBytes).toBe(baseBytes + en.bytes + zh.bytes);
  expect(await deleteVoicePack(baseAssets[0].key)).toBe(false);
  expect(await deleteVoicePack(en.key)).toBe(true);
  expect((await listVoiceModels()).totalBytes).toBe(baseBytes + zh.bytes);
  expect(await deleteVoicePack(zh.key)).toBe(true);
  expect(await listVoiceModels()).toMatchObject({
    baseReady: true,
    totalBytes: baseBytes,
    languages: [],
  });
});

it("clears the base, all packs and remembered language without touching other preferences", async () => {
  for (const item of [...baseAssets, en, zh]) stored.set(item.key, new Response());
  preferences.set("theme", "dark");
  rememberLanguage("zh");
  markUsed("zh");
  await clearVoiceModels();
  expect((await listVoiceModels()).totalBytes).toBe(0);
  expect([...preferences]).toEqual([["theme", "dark"]]);
});
