import { afterEach, beforeEach, expect, it, vi } from "vitest";

const { base, entry, css, preview, icon, diagram, office, officeCss } = vi.hoisted(() => ({
  base: "/dashboard",
  entry: "/dashboard/_app/immutable/entry/start.old.js",
  css: "/dashboard/_app/immutable/assets/app.old.css",
  preview: "/dashboard/file-preview.htm",
  icon: "/dashboard/mcp-icons/github.svg",
  diagram: "/dashboard/_app/immutable/mermaid/chart.js",
  office: "/dashboard/_app/immutable/office/word.js",
  officeCss: "/dashboard/_app/immutable/assets/OfficePreview.hash.css",
}));

vi.mock("$service-worker", () => ({
  base,
  build: [entry, css, diagram, office, officeCss],
  files: [preview, icon, `${base}/tinyasr/tinyasr.wasm`],
  version: "old",
}));

const shell = base + "/";
const origin = "https://example.com";
const html = (text: string) =>
  new Response(text, { headers: { "Content-Type": "Text/HTML; charset=utf-8" } });
const network = vi.fn<typeof fetch>();
const stored = new Map<string, Response>();
const cache = {
  match: async (path: string) => stored.get(path)?.clone(),
  put: vi.fn(async (path: string, response: Response) => {
    stored.set(path, response);
  }),
};
const remove = vi.fn();
const claim = vi.fn();
const skipWaiting = vi.fn();
const handlers = new Map<string, (event: Partial<FetchEvent>) => void>();

beforeEach(async () => {
  vi.resetModules();
  stored.clear();
  vi.stubGlobal("self", {
    location: { origin },
    clients: { claim },
    skipWaiting,
    addEventListener: handlers.set.bind(handlers),
  });
  vi.stubGlobal("caches", {
    open: async (name: string) => {
      expect(name).toBe("pontia-dashboard-old");
      return cache;
    },
    keys: async () => ["pontia-dashboard-previous", "pontia-dashboard-old", "other"],
    delete: remove,
  });
  vi.stubGlobal("fetch", network);
  network.mockImplementation(async (path) => {
    if (path === shell) return html(`import("${entry}")`);
    if (path === preview) return html("preview");
    return new Response("asset");
  });
  await import("../src/service-worker");
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

function lifecycle(type: "install" | "activate") {
  const waitUntil = vi.fn();
  handlers.get(type)!({ waitUntil });
  return waitUntil.mock.calls[0][0] as Promise<void>;
}

function request(path: string, mode: RequestMode = "navigate") {
  const respondWith = vi.fn();
  handlers.get("fetch")!({
    request: { url: origin + path, method: "GET", mode } as Request,
    respondWith,
  });
  return respondWith.mock.calls[0][0] as Promise<Response>;
}

it("keeps the installed shell for offline use even when online navigation returns a new build", async () => {
  await lifecycle("install");
  expect(stored.has(diagram)).toBe(false);
  expect(stored.has(office)).toBe(false);
  expect(stored.has(officeCss)).toBe(false);
  cache.put.mockClear().mockRejectedValue(new Error("quota"));
  const fresh = html("new build");
  network.mockResolvedValueOnce(fresh).mockRejectedValueOnce(new Error("offline"));
  expect(await request(shell)).toBe(fresh);
  expect(await (await request(shell + "settings")).text()).toContain(entry);
  expect(cache.put).not.toHaveBeenCalled();
});

it("caches tinyasr only on first use", async () => {
  const path = `${base}/tinyasr/tinyasr.wasm`;
  await lifecycle("install");
  expect(network).not.toHaveBeenCalledWith(path, expect.anything());
  expect(stored.has(path)).toBe(false);
  await request(path, "cors");
  expect(stored.has(path)).toBe(true);
});

it("rejects a deployment change during installation", async () => {
  network.mockResolvedValueOnce(html(entry.replace("old", "new")));
  await expect(lifecycle("install")).rejects.toThrow(/shell/);
  expect(stored.has(shell)).toBe(false);
});

it("rejects a fallback HTML page during precaching", async () => {
  network.mockImplementation(async () => html(entry));
  await expect(lifecycle("install")).rejects.toThrow(/asset/);
  expect(remove.mock.calls).toEqual([["pontia-dashboard-old"]]);
  expect(stored.has(entry)).toBe(false);
  expect(stored.has(shell)).toBe(false);
});

it("uses the network without caching hashes from another build", async () => {
  const path = entry.replace("old", "new");
  expect(await (await request(path, "cors")).text()).toBe("asset");
  expect(cache.put).not.toHaveBeenCalled();
});

it.each([entry, css, entry.replace("old", "new")])("rejects HTML for %s", async (path) => {
  stored.set(path, html("cached fallback"));
  network.mockResolvedValueOnce(html("network fallback"));
  expect((await request(path, "cors")).type).toBe("error");
  expect(network).toHaveBeenCalledOnce();
  expect(cache.put).not.toHaveBeenCalled();
});

it("caches catalog icons only on first use", async () => {
  await lifecycle("install");
  expect(stored.has(icon)).toBe(false);
  network.mockClear();
  await request(icon, "cors");
  await request(icon, "cors");
  expect(network).toHaveBeenCalledTimes(1);
  expect(stored.has(icon)).toBe(true);
});

it("returns the network asset when runtime caching fails", async () => {
  cache.put.mockRejectedValueOnce(new Error("quota"));
  expect(await (await request(diagram, "cors")).text()).toBe("asset");
});

it("serves the preview document separately and waits for normal activation", async () => {
  await lifecycle("install");
  await lifecycle("activate");
  expect(remove.mock.calls).toEqual([["pontia-dashboard-previous"]]);
  expect(skipWaiting).not.toHaveBeenCalled();
  expect(claim).not.toHaveBeenCalled();
  expect(await (await request(preview)).text()).toBe("preview");
  expect(await (await request(preview + "?theme=dark")).text()).toBe("preview");
});
