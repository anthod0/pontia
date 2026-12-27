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

export async function listVoiceModels() {
  const cache = await caches.open(cacheName);
  const keys = new Set((await cache.keys()).map((request) => request.url));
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

export async function loadAsset(
  asset: Asset,
  signal: AbortSignal,
  progress: (bytes: number) => void,
) {
  const cache = await caches.open(cacheName);
  let response = await cache.match(asset.key);
  if (!response) {
    signal.throwIfAborted();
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
    await cache.put(asset.key, new Response(data));
    response = new Response(data);
  }
  progress(asset.bytes);
  signal.throwIfAborted();
  if (asset.url.endsWith(".gz"))
    response = new Response(response.body!.pipeThrough(new DecompressionStream("gzip")));
  return new Uint8Array(await response.arrayBuffer());
}
