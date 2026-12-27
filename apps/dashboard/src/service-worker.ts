/// <reference lib="webworker" />

import { base, build, files, version } from "$service-worker";

const worker = self as unknown as ServiceWorkerGlobalScope;
const CACHE_NAME = `pontia-dashboard-${version}`;
const APP_SHELL = `${base}/`;
const PREVIEW = `${base}/file-preview.htm`;
const IMMUTABLE = `${base}/_app/immutable/`;
const assets = new Set([...build, ...files]);
const precache = [...assets].filter(
  (path) =>
    !path.startsWith(`${IMMUTABLE}mermaid/`) &&
    !path.startsWith(`${IMMUTABLE}office/`) &&
    !path.startsWith(`${IMMUTABLE}assets/OfficePreview.`) &&
    !path.startsWith(`${base}/tinyasr/`) &&
    !path.startsWith(`${base}/mcp-icons/`),
);

worker.addEventListener("install", (event) => {
  event.waitUntil(install());
});

async function install() {
  // A deploy can change the shell between downloading this worker and installing it.
  const shell = await fetch(APP_SHELL, { cache: "reload" });
  const entries = build.filter(
    (path) => path.startsWith(`${IMMUTABLE}entry/`) && path.endsWith(".js"),
  );
  const html = await shell.clone().text();
  if (
    !shell.ok ||
    !isHtml(shell) ||
    !entries.length ||
    !entries.every((path) => html.includes(path))
  ) {
    throw new Error("Dashboard shell does not match this build");
  }

  const cache = await caches.open(CACHE_NAME);
  try {
    await Promise.all(
      precache.map(async (path) => {
        const response = await fetch(path, { cache: "reload" });
        if (!response.ok || !validAsset(path, response))
          throw new Error(`Invalid dashboard asset: ${path}`);
        await cache.put(path, response);
      }),
    );
    await cache.put(APP_SHELL, shell);
  } catch (error) {
    await caches.delete(CACHE_NAME);
    throw error;
  }
}

// Wait for existing clients to close and leave already loaded pages with their original controller.
worker.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys().then(async (cacheNames) => {
      await Promise.all(
        cacheNames
          .filter(
            (cacheName) => cacheName.startsWith("pontia-dashboard-") && cacheName !== CACHE_NAME,
          )
          .map((cacheName) => caches.delete(cacheName)),
      );
    }),
  );
});

worker.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET") return;

  const url = new URL(request.url);
  const isDashboardRequest =
    url.origin === worker.location.origin &&
    (url.pathname === base || url.pathname.startsWith(`${base}/`));
  if (!isDashboardRequest) return;

  if (assets.has(url.pathname)) {
    event.respondWith(cacheFirst(url.pathname));
    return;
  }

  // A newer online shell can request hashes outside this worker's manifest.
  if (url.pathname.startsWith(IMMUTABLE)) {
    event.respondWith(fetchAsset(request));
    return;
  }

  if (request.mode === "navigate") {
    event.respondWith(networkFirstNavigation(request));
  }
});

async function networkFirstNavigation(request: Request): Promise<Response> {
  try {
    // Only installation can populate the offline shell for this build.
    return await fetch(request);
  } catch (error) {
    const cache = await caches.open(CACHE_NAME);
    const cached = await cache.match(APP_SHELL);
    if (cached) return cached;
    throw error;
  }
}

function isHtml(response: Response): boolean {
  return /^text\/html(?:\s*;|$)/i.test(response.headers.get("content-type") ?? "");
}

function validAsset(path: string, response: Response): boolean {
  // The preview document has its own framing policy and must never use the app shell.
  return path === PREVIEW ? isHtml(response) : !isHtml(response);
}

async function fetchAsset(request: Request): Promise<Response> {
  const response = await fetch(request);
  return isHtml(response) ? Response.error() : response;
}

async function cacheFirst(pathname: string): Promise<Response> {
  const cache = await caches.open(CACHE_NAME);
  const cached = await cache.match(pathname);
  if (cached && validAsset(pathname, cached)) return cached;
  const response = await fetch(pathname);
  if (!validAsset(pathname, response)) return Response.error();
  if (response.ok) await cache.put(pathname, response.clone()).catch(() => {});
  return response;
}
