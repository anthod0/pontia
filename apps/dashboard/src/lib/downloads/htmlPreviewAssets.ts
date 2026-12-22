import { parse } from "es-module-lexer/js";
import type { DeviceRuntime } from "../../device/runtime";
import { rasterTypes } from "./localFilePath";

export interface PreviewContext {
  device?: { fileApi: Pick<DeviceRuntime["fileApi"], "pathFileContent"> };
  sessionId?: string;
  basePath?: string;
}

type Asset = { token: string; mime: string } & (
  | { kind: "binary"; buffer: ArrayBuffer }
  | { kind: "text"; text: string }
);
export type HtmlBundle = { html: string; assets: Asset[] };

const MiB = 1024 * 1024;
const types = new Map(
  Object.entries({
    ...rasterTypes,
    svg: "image/svg+xml",
    css: "text/css",
    js: "text/javascript",
    mjs: "text/javascript",
    json: "application/json",
    webmanifest: "application/manifest+json",
    vtt: "text/vtt",
    woff: "font/woff",
    woff2: "font/woff2",
    ttf: "font/ttf",
    otf: "font/otf",
    mp4: "video/mp4",
    webm: "video/webm",
    ogv: "video/ogg",
    mp3: "audio/mpeg",
    wav: "audio/wav",
    ogg: "audio/ogg",
    m4a: "audio/mp4",
    wasm: "application/wasm",
  }),
);

function resolve(root: string, from: string, value: string) {
  const url = value.trim();
  let path: string;
  try {
    path = decodeURIComponent(url.split(/[?#]/, 1)[0]);
  } catch {
    return;
  }
  if (!path || /^(?:\/|[a-z][\w+.-]*:)|[\\\0]/i.test(path)) return;
  const parts = from.slice(root.length).split("/");
  parts.pop();
  for (const part of path.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") {
      if (!parts.length) return;
      parts.pop();
    } else parts.push(part);
  }
  if (!parts.length) return;
  return {
    path: root + parts.join("/"),
    fragment: url.includes("#") ? url.slice(url.indexOf("#")) : "",
  };
}

type Reference = { start: number; end: number; url: string; module?: boolean; specifier?: boolean };

function cssReferences(text: string) {
  const refs: Reference[] = [];
  const pattern =
    /\/\*[\s\S]*?\*\/|(?:@import\s*|\burl\(\s*)(?:"([^"]*)"|'([^']*)')|\burl\(\s*([^\s'")]+)\s*\)|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/gi;
  for (const match of text.matchAll(pattern)) {
    const url = match[1] ?? match[2] ?? match[3];
    if (!url) continue;
    const start =
      match.index + (match[3] ? match[0].indexOf(url, 4) : match[0].length - url.length - 1);
    refs.push({ start, end: start + url.length, url });
  }
  return refs;
}

function moduleReferences(text: string) {
  const refs: Reference[] = [];
  try {
    const [imports] = parse(text);
    for (const { s, e, d, n } of imports) {
      if (!n || !/^\.\.?\//.test(n)) continue;
      const quote = d >= 0 ? 1 : 0;
      refs.push({ start: s + quote, end: e - quote, url: n, module: true, specifier: true });
    }
  } catch {
    // Leave invalid modules for the browser to diagnose.
  }
  return refs;
}

function srcsetReferences(text: string) {
  const refs: Reference[] = [];
  // Commas within a URL (particularly data URLs) belong to the candidate.
  for (const match of text.matchAll(/(?:^|,)\s*([^,\s]\S*?)(?=,+(?:\s|$)|\s|$)/g)) {
    const url = match[1];
    const end = match.index + match[0].length;
    refs.push({ start: end - url.length, end, url });
  }
  return refs;
}

type Rewrite = (text: string, refs: Reference[], set: (value: string) => void) => void;

function scan(root: ParentNode, rewrite: Rewrite) {
  for (const el of root.querySelectorAll("*")) {
    const tag = el.localName.toLowerCase();
    function attribute(name: string, module = false) {
      const url = el.getAttribute(name);
      if (url)
        rewrite(url, [{ start: 0, end: url.length, url, module }], (value) =>
          el.setAttribute(name, value),
        );
    }
    const style = el.getAttribute("style");
    if (style) rewrite(style, cssReferences(style), (value) => el.setAttribute("style", value));
    if (el instanceof HTMLTemplateElement) scan(el.content, rewrite);
    if (tag === "style")
      rewrite(el.textContent, cssReferences(el.textContent), (value) => (el.textContent = value));
    if (tag === "script") {
      const module = el.getAttribute("type")?.trim().toLowerCase() === "module";
      if (el.hasAttribute("src")) attribute("src", module);
      else if (module)
        rewrite(
          el.textContent,
          moduleReferences(el.textContent),
          (value) => (el.textContent = value),
        );
    }
    if (tag === "link") {
      const rel = el.getAttribute("rel")?.toLowerCase().split(/\s+/) ?? [];
      if (
        rel.some((r) =>
          [
            "stylesheet",
            "icon",
            "apple-touch-icon",
            "preload",
            "modulepreload",
            "manifest",
          ].includes(r),
        )
      )
        attribute("href", rel.includes("modulepreload"));
    }
    if (["img", "source", "video", "audio", "track"].includes(tag)) attribute("src");
    if (tag === "video") attribute("poster");
    if (tag === "img" || tag === "source") {
      const srcset = el.getAttribute("srcset");
      if (srcset)
        rewrite(srcset, srcsetReferences(srcset), (value) => el.setAttribute("srcset", value));
    }
    if (["image", "feimage", "use"].includes(tag)) {
      attribute("href");
      attribute("xlink:href");
    }
  }
}

interface Entry {
  id: number;
  module: boolean;
  asset?: Asset;
  patches: (() => void)[];
  state?: "visiting" | "done";
}

export async function prepareHtmlPreview(
  text: string,
  { device, sessionId, basePath }: PreviewContext,
  signal: AbortSignal,
): Promise<HtmlBundle> {
  signal.throwIfAborted();
  const raw = { html: text, assets: [] };
  if (!device || !sessionId || !basePath) return raw;
  const read = (path: string) => device.fileApi.pathFileContent(sessionId, path, signal);
  const root = basePath.slice(0, basePath.lastIndexOf("/") + 1);
  const nonce = crypto.randomUUID();
  const entries = new Map<string, Entry>();
  const requests = new Map<string, Promise<void>>();
  const assets: Asset[] = [];
  const imports: Record<string, string> = {};
  let total = 0;

  async function load(path: string, entry: Entry) {
    try {
      signal.throwIfAborted();
      const response = await read(path);
      if (!response.ok || !response.body) return;
      const mime =
        types.get(/\.([^./]+)$/.exec(path)?.[1].toLowerCase() ?? "") ??
        (response.headers.get("content-type")?.split(";")[0].trim().toLowerCase() ||
          "application/octet-stream");
      const isText =
        /^(text\/|application\/(?:javascript|json|manifest\+json)|image\/svg\+xml)/.test(mime);
      const limit = (isText ? 5 : 25) * MiB;
      const reader = response.body.getReader();
      const chunks: Uint8Array[] = [];
      let size = 0;
      const cancel = () => {
        void reader.cancel().catch(() => {});
      };
      signal.addEventListener("abort", cancel, { once: true });
      try {
        if (Number(response.headers.get("content-length")) > limit) {
          cancel();
          return;
        }
        while (true) {
          signal.throwIfAborted();
          const { done, value } = await reader.read();
          if (done) break;
          size += value.byteLength;
          if (size > limit || total + size > 50 * MiB) {
            cancel();
            return;
          }
          chunks.push(value);
        }
      } finally {
        signal.removeEventListener("abort", cancel);
      }
      if (total + size > 50 * MiB) return;
      total += size;
      const data = new Uint8Array(size);
      let offset = 0;
      for (const chunk of chunks) {
        data.set(chunk, offset);
        offset += chunk.length;
      }
      const token = `__PONTIA_ASSET_${nonce}_${entry.id}__`;
      entry.asset = isText
        ? { token, mime, kind: "text", text: new TextDecoder().decode(data) }
        : { token, mime, kind: "binary", buffer: data.buffer };
    } catch {
      signal.throwIfAborted();
    }
  }

  function emit(entry: Entry) {
    if (entry.state || !entry.asset) return;
    entry.state = "visiting";
    for (const patch of entry.patches) patch();
    entry.state = "done";
    assets.push(entry.asset);
  }

  const pending = new Set<string>();
  function rewriter(from: string, patches: Entry["patches"]): Rewrite {
    return (source, refs, set) => {
      const replacements = refs.flatMap((ref) => {
        const target = resolve(root, from, ref.url);
        if (!target) return [];
        let entry = entries.get(target.path);
        if (!entry) {
          if (entries.size >= 100) return [];
          entry = { id: entries.size, module: false, patches: [] };
          entries.set(target.path, entry);
          pending.add(target.path);
        }
        if (ref.module && !entry.module) {
          entry.module = true;
          if (requests.has(target.path)) pending.add(target.path);
        }
        return [{ ref, entry, fragment: target.fragment }];
      });
      if (!replacements.length) return;
      patches.push(() => {
        let value = "",
          cursor = 0;
        for (const { ref, entry, fragment } of replacements) {
          if (!entry.asset) continue;
          let replacement = entry.asset.token + fragment;
          if (ref.specifier) {
            const key =
              `@pontia-asset/${entry.id}` +
              (fragment ? encodeURIComponent(fragment).replaceAll("'", "%27") : "");
            imports[key] = replacement;
            replacement = key;
          } else if (entry.state === "visiting") continue;
          emit(entry);
          value += source.slice(cursor, ref.start) + replacement;
          cursor = ref.end;
        }
        if (cursor) set(value + source.slice(cursor));
      });
    };
  }

  const parser = new DOMParser();
  const doc = parser.parseFromString(text, "text/html");
  const patches: Entry["patches"] = [];
  scan(doc, rewriter(basePath, patches));
  // Discover breadth-first so the shortest path determines the depth budget.
  for (let depth = 1; pending.size && depth <= 8; depth++) {
    const level = [...pending];
    pending.clear();
    for (let i = 0; i < level.length; i += 6) {
      await Promise.all(
        level.slice(i, i + 6).map((path) => {
          if (!requests.has(path)) requests.set(path, load(path, entries.get(path)!));
          return requests.get(path);
        }),
      );
      signal.throwIfAborted();
    }
    for (const path of level) {
      const entry = entries.get(path)!;
      pending.delete(path);
      if (entry.patches.length) continue;
      const asset = entry.asset;
      if (asset?.kind !== "text") continue;
      const rewrite = rewriter(path, entry.patches);
      if (asset.mime === "image/svg+xml") {
        const svg = parser.parseFromString(asset.text, "image/svg+xml");
        scan(svg, rewrite);
        if (entry.patches.length)
          entry.patches.push(() => (asset.text = new XMLSerializer().serializeToString(svg)));
      } else if (asset.mime === "text/css" || entry.module) {
        rewrite(
          asset.text,
          asset.mime === "text/css" ? cssReferences(asset.text) : moduleReferences(asset.text),
          (value) => (asset.text = value),
        );
      }
    }
  }
  for (const patch of patches) patch();
  if (!assets.length) return raw;
  if (Object.keys(imports).length) {
    const map = doc.querySelector('script[type="importmap"]') ?? doc.createElement("script");
    map.setAttribute("type", "importmap");
    let existing;
    try {
      existing = JSON.parse(map.textContent);
    } catch {
      existing = {};
    }
    map.textContent = JSON.stringify({
      ...existing,
      imports: { ...existing?.imports, ...imports },
    }).replaceAll("<", "\\u003c");
    doc.head.prepend(map);
  }
  const doctype = doc.doctype ? new XMLSerializer().serializeToString(doc.doctype) : "";
  return { html: doctype + doc.documentElement.outerHTML, assets };
}
