import { expect, test, vi } from "vitest";
import { prepareHtmlPreview } from "../src/lib/downloads/htmlPreviewAssets";

function fixture(read: (path: string) => Response | Promise<Response> = () => new Response("")) {
  const pathFileContent = vi.fn(async (_session: string, path: string, _signal?: AbortSignal) =>
    read(path),
  );
  const controller = new AbortController();
  const prepare = (text: string) =>
    prepareHtmlPreview(
      text,
      { device: { fileApi: { pathFileContent } }, sessionId: "s", basePath: "/out/index.html" },
      controller.signal,
    );
  return {
    prepare,
    controller,
    pathFileContent,
    paths: () => pathFileContent.mock.calls.map((call) => call[1]),
  };
}

test("keeps raw text without context or local references and rejects path escapes", async () => {
  const { prepare, paths, controller } = fixture();
  const text = '<img src="ok.png">';
  expect(await prepareHtmlPreview(text, {}, controller.signal)).toEqual({ html: text, assets: [] });
  const html =
    '<a href="a">a</a><form action="b"></form><svg><use href="#here"/></svg>' +
    [
      "/root",
      "//cdn/x",
      "../secret",
      "a/../../secret",
      "%2e%2e%2fsecret",
      "%2froot",
      "..\\secret",
      "http:x",
      "https:x",
      "data:x",
      "blob:x",
      "mailto:x",
      "javascript:x",
      "%zz",
    ]
      .map((src) => `<img src="${src}">`)
      .join("");
  expect(await prepare(html)).toEqual({ html, assets: [] });
  expect(paths()).toEqual([]);
});

test("rewrites templates, srcset, media, styles and SVG fragments once per path", async () => {
  const { prepare, paths } = fixture();
  const source = `<!doctype html><template><img src="a%20b.png?v=1" srcset="data:image/png;base64,abc 1x, a%20b.png 2x"></template>
  <video poster="./a%20b.png" src="v.mp4"><track src="t.vtt"><source srcset="a%20b.png 1x, b.png 2x"></video>
  <audio src="music.mp3"></audio><svg><use xlink:href="icon.svg#mark"/><feImage href="b.png"/><image href="b.png"/></svg>
  <style>i{background:url(b.png)}</style><i style="background:url('b.png')"></i>`;
  const { html, assets } = await prepare(source);
  expect(paths()).toEqual([
    "/out/a b.png",
    "/out/v.mp4",
    "/out/t.vtt",
    "/out/b.png",
    "/out/music.mp3",
    "/out/icon.svg",
  ]);
  expect(html).toContain(`data:image/png;base64,abc 1x, ${assets[0].token} 2x`);
  expect(html).toContain(assets[5].token + "#mark");
  expect(html.split(assets[3].token)).toHaveLength(6);
  expect(html).toMatch(/^<!DOCTYPE html>/);
  expect((await prepare(source)).assets[0].token).not.toEqual(assets[0].token);
});

test("orders nested CSS leaves first, dropping cycle edges and respecting the original root", async () => {
  const { prepare, paths } = fixture(
    (path) =>
      new Response(
        path.endsWith("main.css")
          ? '@import "sub/theme.css";'
          : path.endsWith("theme.css")
            ? '@import url(../main.css); p{background:url("../../bg.png");src:url(../../../secret)}'
            : "",
      ),
  );
  const { assets } = await prepare('<link rel="stylesheet" href="css/main.css">');
  expect(paths()).toEqual(["/out/css/main.css", "/out/css/sub/theme.css", "/out/bg.png"]);
  expect(assets[1]).toMatchObject({
    text: `@import url(../main.css); p{background:url("${assets[0].token}");src:url(../../../secret)}`,
  });
  expect(assets[2]).toMatchObject({ text: `@import "${assets[1].token}";` });
});

test("merges import maps and handles cycles, re-exports and dynamic strings", async () => {
  const { prepare, paths } = fixture(
    (path) =>
      new Response(
        path.endsWith("a.js")
          ? 'export {b} from "./sub/b.mjs"; // import "./ignored.js"'
          : 'import "../a.js"; import(name)',
      ),
  );
  const { html, assets } =
    await prepare(`<script type="importmap">{"imports":{"keep":"https://example.com/x"}}</script>
  <script type="module">import("./a.js");import "bare";</script><script type="module" src="a.js"></script>`);
  expect(paths()).toEqual(["/out/a.js", "/out/sub/b.mjs"]);
  const doc = new DOMParser().parseFromString(html, "text/html");
  expect(JSON.parse(doc.head.firstElementChild!.textContent).imports).toEqual({
    keep: "https://example.com/x",
    "@pontia-asset/0": assets[1].token,
    "@pontia-asset/1": assets[0].token,
  });
  expect(html).toContain('import("@pontia-asset/0");import "bare";');
  expect(assets[0]).toMatchObject({ text: 'import "@pontia-asset/0"; import(name)' });
  expect(assets[1]).toMatchObject({
    text: 'export {b} from "@pontia-asset/1"; // import "./ignored.js"',
  });
});

test("uses extension then response MIME and preserves failed references", async () => {
  const { prepare } = fixture((path) => {
    if (path.endsWith("missing")) return new Response(null, { status: 404 });
    if (path.endsWith("denied")) throw Error("403");
    return new Response(new Uint8Array([1]), {
      headers: path.endsWith("bin") ? {} : { "Content-Type": "audio/flac" },
    });
  });
  const { html, assets } = await prepare(
    '<script src="x.JS"></script><audio src="a.custom"></audio><img src="a.bin"><img src="missing"><img src="denied">',
  );
  expect(assets.map((a) => a.mime)).toEqual([
    "text/javascript",
    "audio/flac",
    "application/octet-stream",
  ]);
  expect(html).toContain('<img src="missing"><img src="denied">');
});

test("limits depth to eight", async () => {
  const { prepare, paths } = fixture(
    (path) => new Response(`@import "${Number(path[5]) + 1}.css";`),
  );
  expect((await prepare('<style>@import "1.css";</style>')).assets).toHaveLength(8);
  expect(paths()).toHaveLength(8);
});

test("limits unique requests to 100 and concurrency to six", async () => {
  let active = 0,
    peak = 0;
  const { prepare, paths } = fixture(async () => {
    peak = Math.max(peak, ++active);
    await Promise.resolve();
    active--;
    return new Response("ok");
  });
  await prepare(Array.from({ length: 110 }, (_, i) => `<img src="${i}.png">`).join(""));
  expect(paths()).toHaveLength(100);
  expect(peak).toBe(6);
});

test("enforces text, binary and total byte limits even without content-length", async () => {
  const chunk = new Uint8Array(1024 * 1024);
  const { prepare } = fixture(
    (path) =>
      new Response(
        new ReadableStream({
          start(controller) {
            for (let i = 0; i < parseInt(path.slice(5)); i++) controller.enqueue(chunk);
            controller.close();
          },
        }),
      ),
  );
  const { assets, html } = await prepare(
    '<script src="6.js"></script><img src="26.png"><img src="25.png"><img src="25b.png"><img src="24.png">',
  );
  expect(assets).toHaveLength(2);
  expect(html).toContain('src="6.js"');
  expect(html).toContain('src="26.png"');
});

test("propagates abort to the API and cancels a pending stream", async () => {
  const cancel = vi.fn();
  const { prepare, controller, pathFileContent } = fixture(
    () => new Response(new ReadableStream({ cancel })),
  );
  const pending = prepare('<img src="x.png">');
  await new Promise((resolve) => setTimeout(resolve, 0));
  controller.abort();
  await expect(pending).rejects.toMatchObject({ name: "AbortError" });
  expect(pathFileContent).toHaveBeenCalledWith("s", "/out/x.png", controller.signal);
  expect(cancel).toHaveBeenCalled();
});
