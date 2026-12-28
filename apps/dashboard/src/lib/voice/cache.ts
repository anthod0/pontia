import { baseAssets, packs, packFor, type Asset } from "./models";

const cacheName = "pontia-voice";
const last = "pontia.voice.language";
const used = (pack: Asset) => "pontia.voice.used." + pack.key;

export function initialLanguage(locale: string) {
  const saved = localStorage.getItem(last);
  if (saved && packFor(saved)) return saved;
  const language = locale.split("-")[0];
  return packFor(language) ? language : "en";
}
export function rememberLanguage(language: string) {
  localStorage.setItem(last, language);
}
export function markUsed(language: string) {
  const pack = packFor(language);
  if (pack) localStorage.setItem(used(pack), String(Date.now()));
}

async function cachedKeys() {
  const cache = await caches.open(cacheName);
  return new Set((await cache.keys()).map((request) => request.url));
}

export async function downloadVoiceModels(
  pack: Asset | undefined,
  signal: AbortSignal,
  progress: (loaded: number, total: number) => void,
) {
  const keys = await cachedKeys();
  signal.throwIfAborted();
  const missing = (pack ? [...baseAssets, pack] : baseAssets).filter((file) => !keys.has(file.key));
  const total = missing.reduce((sum, file) => sum + file.bytes, 0);
  let loaded = 0;
  progress(0, total);
  for (const file of missing) {
    await loadAsset(file, signal, (bytes) => progress(loaded + bytes, total), "cache");
    loaded += file.bytes;
  }
}

export async function listVoiceModels() {
  const keys = await cachedKeys();
  const installed = (asset: Asset) => keys.has(asset.key);
  const base = baseAssets.filter(installed);
  const languages = packs
    .filter(installed)
    .map((pack) => ({ ...pack, lastUsed: Number(localStorage.getItem(used(pack))) }))
    .sort((a, b) => b.lastUsed - a.lastUsed);
  const baseBytes = base.reduce((sum, file) => sum + file.bytes, 0);
  return {
    baseReady: base.length === baseAssets.length,
    baseBytes,
    languages,
    totalBytes: languages.reduce((sum, pack) => sum + pack.bytes, baseBytes),
  };
}

export async function deleteVoicePack(key: string) {
  const pack = packs.find((item) => item.key === key);
  if (!pack) return false;
  localStorage.removeItem(used(pack));
  return (await caches.open(cacheName)).delete(pack.key);
}

export async function clearVoiceModels() {
  await caches.delete(cacheName);
  localStorage.removeItem(last);
  for (const pack of packs) localStorage.removeItem(used(pack));
}

type LoadArgs = [asset: Asset, signal: AbortSignal, progress: (bytes: number) => void];

export function loadAsset(...args: [...LoadArgs, "cache"]): Promise<undefined>;
export function loadAsset(...args: LoadArgs): Promise<Uint8Array<ArrayBuffer>>;
export async function loadAsset(...[asset, signal, progress, mode]: [...LoadArgs, "cache"?]) {
  const cache = await caches.open(cacheName);
  let response = await cache.match(asset.key);
  if (!response) {
    signal.throwIfAborted();
    progress(0);
    // oxlint-disable-next-line no-restricted-globals -- Public model assets are independent of device ApiAccess.
    const remote = await fetch(asset.url, {
      signal,
      cache: "no-store",
      credentials: "omit",
      referrerPolicy: "no-referrer",
    });
    if (!remote.ok || !remote.body) throw new Error("Voice download failed: " + remote.status);
    const reader = remote.body.getReader();
    const data = new Uint8Array(asset.bytes);
    let offset = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      data.set(value, offset);
      offset += value.length;
      progress(offset);
    }
    const digest = await crypto.subtle.digest("SHA-256", data);
    const hash = btoa(String.fromCharCode(...new Uint8Array(digest)))
      .replaceAll("+", "-")
      .replaceAll("/", "_");
    if (offset !== asset.bytes || hash !== asset.hash)
      throw new Error("Invalid voice asset: " + asset.url);
    signal.throwIfAborted();
    response = new Response(data);
    await cache.put(asset.key, mode === "cache" ? response : new Response(data));
  }
  signal.throwIfAborted();
  if (mode === "cache") return;
  if (asset.url.endsWith(".gz"))
    response = new Response(response.body!.pipeThrough(new DecompressionStream("gzip")));
  return new Uint8Array(await response.arrayBuffer());
}
