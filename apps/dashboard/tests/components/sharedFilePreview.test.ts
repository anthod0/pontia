import { readFileSync } from "node:fs";
import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import SharedFilePreviewHarness from "./SharedFilePreviewHarness.svelte";
import { get } from "svelte/store";
import { downloads } from "../../src/lib/downloads/manager";
import { testDevice } from "../deviceFixture";
import { token } from "../../src/stores/auth";
import { VisibleObserver } from "./fileCardFixture";

beforeEach(() => {
  token.set("shared-preview-token");
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  token.set("");
});

test("an attached text file opens in the file preview panel", async () => {
  const fetch = vi.fn().mockResolvedValue(new Response("# Notes\n"));
  vi.stubGlobal("fetch", fetch);
  render(SharedFilePreviewHarness, { paths: ["/tmp/out/notes.md"] });
  expect(fetch).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Preview notes.md" }));
  const panel = screen.getByRole("complementary");
  await within(panel).findByRole("heading", { name: "Notes" });
  expect(within(panel).getByTitle("/tmp/out/notes.md")).toHaveTextContent("/tmp/out/notes.md");
  const request = new URL(fetch.mock.calls[0][0], "http://localhost");
  expect(request.pathname).toBe("/api/v1/sessions/session-1/files/content");
  expect(request.searchParams.get("path")).toBe("/tmp/out/notes.md");
});

test.each(["article.mdx", "article.svx"])(
  "%s renders as Markdown and exposes its source",
  async (name) => {
    const source = "# Article\n\n**Rendered** content.\n";
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(source)));
    render(SharedFilePreviewHarness, { paths: [`/tmp/${name}`] });
    await fireEvent.click(screen.getByRole("button", { name: `Preview ${name}` }));
    const panel = within(screen.getByRole("complementary"));
    expect(await panel.findByRole("heading", { name: "Article" })).toBeVisible();
    expect(panel.getByText("Rendered").tagName).toBe("STRONG");
    await fireEvent.click(panel.getByRole("tab", { name: "Source" }));
    expect(panel.getByRole("tabpanel", { name: "Source" }).textContent).toBe(source);
  },
);

test("the public HTML preview allows web form submissions without restricting scripts or fetch", () => {
  const headers = readFileSync("public/_headers", "utf8").split("/file-preview.htm")[1];
  expect(headers).toContain(
    "Content-Security-Policy: frame-ancestors 'self'; object-src 'none'; form-action https: http:\n",
  );
});

test.each(["demo.html", "demo.HTM", "demo.SVG"])(
  "opens %s in a sandbox and switches to source",
  async (name) => {
    const html = name.endsWith(".SVG")
      ? '<svg xmlns="http://www.w3.org/2000/svg"><circle r="3"/></svg>'
      : "<img src='https://example.com/logo.png'><button onclick='this.textContent = 42'>Click</button>";
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(html)));
    render(SharedFilePreviewHarness, { paths: [`/tmp/${name}`] });
    await fireEvent.click(screen.getByRole("button", { name: `Preview ${name}` }));
    const panel = within(screen.getByRole("complementary"));
    const frame = await panel.findByTitle(`Preview ${name}`);
    expect(frame).toBeInstanceOf(HTMLIFrameElement);
    const shell = (frame as HTMLIFrameElement).contentDocument!;
    shell.open();
    shell.write(readFileSync("public/file-preview.htm", "utf8"));
    shell.close();
    await fireEvent.load(frame);
    await vi.waitFor(() => expect(shell.querySelector("iframe")).toBeTruthy());
    const sandbox = shell.querySelector("iframe")!;
    expect(sandbox.getAttribute("sandbox")?.split(/\s+/).sort()).toEqual([
      "allow-downloads",
      "allow-forms",
      "allow-modals",
      "allow-popups",
      "allow-popups-to-escape-sandbox",
      "allow-scripts",
    ]);
    expect(sandbox.src).toBe((frame as HTMLIFrameElement).src);
    expect(sandbox.hasAttribute("srcdoc")).toBe(false);
    const send = vi.spyOn(sandbox.contentWindow!, "postMessage");
    const ready = new MessageEvent("message", {
      source: sandbox.contentWindow,
      origin: "null",
      data: { type: "ready", nonce: sandbox.name },
    });
    shell.defaultView!.dispatchEvent(ready);
    shell.defaultView!.dispatchEvent(ready);
    expect(send).toHaveBeenCalledExactlyOnceWith({ nonce: sandbox.name, html, assets: [] }, "*");

    await fireEvent.click(panel.getByRole("tab", { name: "Source" }));
    expect(frame).not.toBeInTheDocument();
    expect(panel.getByRole("tabpanel", { name: "Source" }).textContent).toBe(html);
    await fireEvent.click(panel.getByRole("tab", { name: "Preview" }));
    expect(await panel.findByTitle(`Preview ${name}`)).toHaveAttribute(
      "src",
      expect.stringContaining("file-preview.htm"),
    );
  },
);

test("the opaque runner rewrites history and reloads assets with a fresh nonce", () => {
  const source = readFileSync("public/file-preview.htm", "utf8");
  const frame = document.createElement("iframe");
  frame.src = "/dashboard/file-preview.htm";
  document.body.append(frame);
  const shell = frame.contentDocument!;
  shell.open();
  shell.write(source);
  shell.close();
  const host = frame.contentWindow!;
  const token = "__PONTIA_ASSET_abc_0__";
  const bundle = {
    html: `<img src="${token}"><script>history.replaceState(null, '', '?dark')</script>`,
    assets: [{ kind: "binary", token, mime: "image/png", buffer: new ArrayBuffer(1) }],
  };
  shell.dispatchEvent(new CustomEvent("preview-html", { detail: bundle }));
  const sandbox = shell.querySelector("iframe")!;
  const runner = sandbox.contentWindow!;
  // jsdom doesn't apply iframe sandbox flags or populate postMessage source/origin.
  Object.defineProperty(runner, "origin", { value: "null" });
  runner.name = sandbox.name;
  const revoke = vi.fn();
  Object.assign(runner.document.defaultView!.URL, {
    createObjectURL: () => "blob:null/image",
    revokeObjectURL: revoke,
  });
  const ready = vi.spyOn(host, "postMessage");
  runner.document.open();
  runner.document.write(source);
  runner.document.close();
  expect(runner.name).toBe("");
  expect(ready).toHaveBeenCalledWith({ type: "ready", nonce: sandbox.name }, host.origin);
  const send = vi.spyOn(runner, "postMessage");
  function message(source: Window, origin: string, data: unknown) {
    host.dispatchEvent(new MessageEvent("message", { source, origin, data }));
  }
  const request = ready.mock.calls[0][0];
  message(window, "null", request);
  message(runner, host.origin, request);
  message(runner, "null", { type: "ready", nonce: "wrong" });
  expect(send).not.toHaveBeenCalled();
  message(runner, "null", request);
  expect(send).toHaveBeenCalledExactlyOnceWith({ nonce: sandbox.name, ...bundle }, "*");
  runner.dispatchEvent(
    new MessageEvent("message", { source: host, origin: host.origin, data: send.mock.calls[0][0] }),
  );
  expect(runner.document.querySelector("img")?.src).toBe("blob:null/image");
  expect(runner.location.search).toBe("?dark");
  runner.dispatchEvent(new Event("pagehide"));
  expect(revoke).toHaveBeenCalledWith("blob:null/image");

  runner.document.open();
  runner.document.write(source);
  runner.document.close();
  expect(ready).toHaveBeenLastCalledWith(
    { type: "reload", search: "?dark", hash: "" },
    host.origin,
  );
  message(runner, "null", ready.mock.calls.at(-1)![0]);
  const next = shell.querySelector("iframe")!;
  expect(next.name).not.toBe(sandbox.name);
  expect(next.src).toBe(frame.src + "?dark");
  const resend = vi.spyOn(next.contentWindow!, "postMessage");
  message(next.contentWindow!, "null", { type: "ready", nonce: next.name });
  expect(resend).toHaveBeenCalledExactlyOnceWith({ nonce: next.name, ...bundle }, "*");
  frame.remove();
});

test("oversized HTML shows the 25 MiB preview limit", async () => {
  const response = new Response("", {
    headers: { "Content-Length": String(25 * 1024 * 1024 + 1) },
  });
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response));
  render(SharedFilePreviewHarness, { paths: ["/tmp/demo.html"] });
  await fireEvent.click(screen.getByRole("button", { name: "Preview demo.html" }));
  const panel = within(screen.getByRole("complementary"));
  expect(await panel.findByText(/25 MiB for HTML and SVG/)).toBeVisible();
});

test("a card reads each file's details with a HEAD request on the path route", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  const fetch = vi.fn().mockResolvedValue(
    new Response(null, {
      headers: {
        "Content-Length": "2048",
        "Content-Type": "application/pdf",
        ETag: 'W/"2048-42"',
      },
    }),
  );
  vi.stubGlobal("fetch", fetch);
  render(SharedFilePreviewHarness, { paths: ["/tmp/out/report.pdf"] });
  expect(await screen.findByText("PDF · 2 KiB")).toBeInTheDocument();
  const [url, init] = fetch.mock.calls[0];
  expect(init.method).toBe("HEAD");
  expect(new URL(url, "http://localhost").searchParams.get("path")).toBe("/tmp/out/report.pdf");
});

test("file details include the ETag from the HEAD response", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(
      new Response(null, {
        headers: {
          "Content-Length": "2048",
          "Content-Type": "image/png",
          ETag: 'W/"2048-42"',
        },
      }),
    ),
  );

  await expect(testDevice.fileApi.pathFileInfo("session-1", "/tmp/out/chart.png")).resolves.toEqual(
    {
      size: 2048,
      media_type: "image/png",
      etag: 'W/"2048-42"',
    },
  );
});

test("an attached file the preview panel cannot show has no preview action", () => {
  render(SharedFilePreviewHarness, { paths: ["/tmp/out/demo.mkv"] });
  expect(screen.queryByRole("button", { name: "Preview demo.mkv" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Download demo.mkv" })).toBeInTheDocument();
});

test("a missing attached file loses its download and preview actions", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  const unregister = downloads.registerDevice(testDevice);
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(new Response(null, { status: 404, statusText: "Not Found" })),
  );
  try {
    render(SharedFilePreviewHarness, { paths: ["/tmp/missing.txt"] });
    expect(await screen.findByRole("alert")).toHaveTextContent("File no longer exists");
    expect(screen.queryByRole("button", { name: "Preview missing.txt" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Download missing.txt" })).not.toBeInTheDocument();
  } finally {
    for (const task of get(downloads)) downloads.cancel(task.id);
    unregister();
  }
});

test.each([
  ["report.CSV", ","],
  ["report.tsv", "\t"],
])(
  "%s opens as a table, cycles sort order and exposes the original source",
  async (name, delimiter) => {
    const source = [
      ["Item", "Value"],
      ["Item10", "2.5"],
      ["Item2", "-1"],
      ["Item1", "10"],
    ]
      .map((row) => row.join(delimiter))
      .join("\n");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(source)));
    render(SharedFilePreviewHarness, { paths: [`/tmp/${name}`] });
    await fireEvent.click(screen.getByRole("button", { name: `Preview ${name}` }));
    const table = within(await screen.findByRole("table"));
    const items = () =>
      table
        .getAllByRole("row")
        .slice(1)
        .map((row) => within(row).getAllByRole("cell")[0].textContent);
    const value = table.getByRole("button", { name: "Value" });
    await fireEvent.click(value);
    expect(items()).toEqual(["Item2", "Item10", "Item1"]);
    await fireEvent.click(value);
    expect(items()).toEqual(["Item1", "Item10", "Item2"]);
    await fireEvent.click(value);
    expect(items()).toEqual(["Item10", "Item2", "Item1"]);
    await fireEvent.click(table.getByRole("button", { name: "Item" }));
    expect(items()).toEqual(["Item1", "Item2", "Item10"]);
    await fireEvent.click(screen.getByRole("tab", { name: "Source" }));
    expect(screen.getByRole("tabpanel", { name: "Source" }).textContent).toBe(source);
    await fireEvent.click(screen.getByRole("tab", { name: "Preview" }));
    expect(await screen.findByRole("table")).toBeVisible();
  },
);

test.each([
  ["nested.JSON", '{"settings":{"ports":[8080]},"active":true}'],
  ["nested.yaml", "settings:\n  ports: [8080]\nactive: true"],
  ["nested.yml", "settings: {ports: [8080]}\nactive: true"],
])("browses %s as a tree and switches to its original source", async (name, source) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(source)));
  render(SharedFilePreviewHarness, { paths: [`/tmp/${name}`] });
  await fireEvent.click(screen.getByRole("button", { name: `Preview ${name}` }));
  const panel = within(screen.getByRole("complementary"));
  const settings = await panel.findByRole("button", { name: /settings.*\{1\}/ });
  expect(settings).toHaveAttribute("aria-expanded", "false");
  await fireEvent.click(settings);
  expect(panel.getByRole("button", { name: /ports.*\[1\]/ })).toBeVisible();
  await fireEvent.click(settings);
  expect(panel.queryByRole("button", { name: /ports/ })).toBeNull();
  await fireEvent.click(panel.getByRole("button", { name: "Expand all" }));
  expect(panel.getByText("8080")).toBeVisible();
  await fireEvent.click(panel.getByRole("button", { name: "Collapse all" }));
  expect(panel.queryByText("8080")).toBeNull();
  expect(panel.queryByRole("button", { name: /settings/ })).toBeNull();
  await fireEvent.click(panel.getByRole("tab", { name: "Source" }));
  expect(panel.getByRole("tabpanel", { name: "Source" }).textContent).toBe(source);
  await fireEvent.click(panel.getByRole("tab", { name: "Preview" }));
  expect(panel.getByRole("button", { name: "Expand all" })).toBeVisible();
});

test.each([
  ["empty.json", ""],
  ["bad.json", "{missing: true}"],
  ["bad.yml", "broken: ["],
])("keeps the source accessible when %s cannot be parsed", async (name, source) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(source)));
  render(SharedFilePreviewHarness, { paths: [`/tmp/${name}`] });
  await fireEvent.click(screen.getByRole("button", { name: `Preview ${name}` }));
  const panel = within(screen.getByRole("complementary"));
  expect(await panel.findByRole("alert")).toBeVisible();
  await fireEvent.click(panel.getByRole("tab", { name: "Source" }));
  expect(panel.getByRole("tabpanel", { name: "Source" }).textContent).toBe(source);
});

test("identical HTML resolves assets from each file's own directory", async () => {
  const paths: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string) => {
      const path = new URL(input, "http://localhost").searchParams.get("path")!;
      paths.push(path);
      return new Response(path.endsWith(".html") ? '<img src="p.png">' : new Uint8Array([42]));
    }),
  );
  render(SharedFilePreviewHarness, { paths: ["/one/a.html", "/two/b.html"] });
  for (const [directory, file] of [
    ["one", "a.html"],
    ["two", "b.html"],
  ]) {
    await fireEvent.click(screen.getByRole("button", { name: "Preview " + file }));
    const frame = (await within(screen.getByRole("complementary")).findByTitle(
      "Preview " + file,
    )) as HTMLIFrameElement;
    const receive = vi.fn();
    frame.contentDocument!.addEventListener("preview-html", receive);
    await fireEvent.load(frame);
    await vi.waitFor(() => expect(receive).toHaveBeenCalledOnce());
    expect(paths).toContain(`/${directory}/p.png`);
    const { assets, html } = receive.mock.calls[0][0].detail;
    expect(assets).toMatchObject([{ kind: "binary", mime: "image/png" }]);
    expect(html).toContain(assets[0].token);
    await fireEvent.click(
      within(screen.getByRole("complementary")).getByRole("button", { name: /close/i }),
    );
  }
});

test.each(["notes.docx", "table.xlsx"])(
  "fetches %s on click and offers the original after a parse error",
  async (name) => {
    const fetch = vi.fn().mockResolvedValue(new Response("damaged document"));
    vi.stubGlobal("fetch", fetch);
    render(SharedFilePreviewHarness, { paths: ["/tmp/" + name] });
    expect(fetch).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Preview " + name }));
    const panel = within(screen.getByRole("complementary"));
    expect(await panel.findByRole("alert")).toHaveTextContent("Unable to preview this document");
    expect(panel.getByRole("button", { name: "Download" })).toBeEnabled();
  },
);

test("the public dashboard allows Blob media", () => {
  expect(readFileSync("public/_headers", "utf8").split("/file-preview.htm")[0]).toContain(
    "media-src 'self' blob:;",
  );
});

test("an attached audio file offers download on playback error", async () => {
  const fetch = vi.fn().mockResolvedValue(new Response("audio"));
  vi.stubGlobal("fetch", fetch);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:audio");
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  render(SharedFilePreviewHarness, { paths: ["/tmp/voice.mp3"] });
  expect(fetch).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Preview voice.mp3" }));
  const audio = await screen.findByLabelText("voice.mp3");
  expect(audio.tagName).toBe("AUDIO");
  expect(audio).toHaveAttribute("controls");
  expect(audio).not.toHaveAttribute("autoplay");
  await fireEvent.error(audio);
  expect(await screen.findByRole("alert")).toHaveTextContent("Unable to play");
  expect(screen.getByRole("button", { name: "Download" })).toBeEnabled();
  expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:audio");
});

test("the Dashboard allows Blob frames while blocking object embeds", () => {
  const policy = readFileSync("public/_headers", "utf8").split("/file-preview.htm")[0];
  expect(policy).toContain("frame-src 'self' http: https: blob:;");
  expect(policy).toContain("object-src 'none';");
});

test("an attached PDF loads on click and releases its URL on close", async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(new Uint8Array([37, 0, 255])));
  vi.stubGlobal("fetch", fetch);
  const create = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:pdf");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  render(SharedFilePreviewHarness, { paths: ["/tmp/report.PDF"] });
  expect(fetch).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Preview report.PDF" }));
  const panel = within(screen.getByRole("complementary"));
  expect(await panel.findByTitle("Preview report.PDF")).toHaveAttribute("src", "blob:pdf");
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({ type: "application/pdf", size: 3 }),
  );
  expect(panel.getByRole("link", { name: "Open in new tab" })).toHaveAttribute("href", "blob:pdf");
  await fireEvent.click(panel.getByRole("button", { name: "Close file" }));
  expect(revoke).toHaveBeenCalledWith("blob:pdf");
});

test.each([true, false])(
  "oversized PDF cancels the stream (declared size %s)",
  async (declared) => {
    const cancel = vi.fn();
    const limit = 25 * 1024 * 1024;
    const stream = new ReadableStream({
      start(controller) {
        if (!declared) controller.enqueue(new Uint8Array(limit + 1));
      },
      cancel,
    });
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(
        new Response(stream, {
          headers: declared ? { "Content-Length": String(limit + 1) } : {},
        }),
      ),
    );
    render(SharedFilePreviewHarness, { paths: ["/tmp/large.pdf"] });
    await fireEvent.click(screen.getByRole("button", { name: "Preview large.pdf" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("25 MiB");
    expect(cancel).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Download" })).toBeVisible();
  },
);
