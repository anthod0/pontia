import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import MarkdownFilePreview from "../../src/components/chat/MarkdownFilePreview.svelte";
import { deviceContext } from "../../src/device/context";
import {
  externalImage,
  localImagePath,
} from "../../src/lib/components/ai-elements/message/markdownImage";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function png() {
  return new Response("png", { headers: { "Content-Type": "image/png" } });
}

test("visible Markdown, reference and HTML images all use restricted file reads", async () => {
  const markdownImage = vi.fn(async (...args: unknown[]) =>
    args[2] === "logo.svg"
      ? new Response("<svg/>", { headers: { "Content-Type": "image/svg+xml" } })
      : png(),
  );
  const visible: (() => void)[] = [];
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        visible.push(() => callback([{ isIntersecting: true }]));
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:preview");
  const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const { container, unmount } = render(MarkdownFilePreview, {
    context: new Map([[deviceContext, { fileApi: { markdownImage }, access: {} }]]),
    props: {
      sessionId: "s",
      linkBase: "/work/docs/page.md",
      content: [
        "![inline](file:///tmp/simple%20name.png)",
        "![logo](logo.svg)",
        "![reference][photo]",
        '<img src="/work/html.png" alt="html" width="120" height="40" title="example" onerror="bad()" onload="bad()" srcset="evil" style="color:red">',
        "[![linked](linked.png)](https://example.com)",
        "[photo]: ../reference.jpg",
      ].join("\n\n"),
    },
  });
  expect(markdownImage).not.toHaveBeenCalled();
  visible.forEach((show) => show());
  await waitFor(() => expect(container.querySelectorAll("img")).toHaveLength(5));
  expect(screen.getByAltText("logo").getAttribute("src")).toMatch(/^data:image\/svg\+xml;/);
  for (const path of ["/tmp/simple name.png", "../reference.jpg", "/work/html.png", "linked.png"]) {
    expect(markdownImage).toHaveBeenCalledWith(
      "s",
      "/work/docs/page.md",
      path,
      expect.any(AbortSignal),
    );
  }
  expect(
    container.querySelector("img[onerror],img[onload],img[srcset],img[style],a button,a a"),
  ).toBeNull();
  expect(screen.getByAltText("html")).toHaveAttribute("width", "120");
  expect(screen.getByAltText("html")).toHaveAttribute("title", "example");
  expect(screen.getByAltText("linked").closest("a")).toHaveAttribute("href", "https://example.com");
  await unmount();
  expect(revoke).toHaveBeenCalledTimes(4);
  expect((markdownImage.mock.calls[0][3] as AbortSignal).aborted).toBe(true);
});

test("no session never fetches a local URL, HTTPS needs a click and fails closed", async () => {
  const fetch = vi.fn(async () => png());
  vi.stubGlobal("fetch", fetch);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:preview");
  const { container } = render(MarkdownFilePreview, {
    props: {
      autoLoadImages: false,
      content:
        '![local](/api/private)\n\n<img src="https://cdn.example.com/image.png" alt="external">\n\n<img src="javascript:alert(1)" onerror="bad()">',
    },
  });
  expect(container.querySelector("img")).toBeNull();
  expect(fetch).not.toHaveBeenCalled();
  expect(screen.getByText("cdn.example.com")).toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button"));
  const image = await screen.findByAltText("external");
  expect(image).toHaveAttribute("src", "https://cdn.example.com/image.png");
  expect(image).toHaveAttribute("referrerpolicy", "no-referrer");
  expect(fetch).not.toHaveBeenCalled();
  await fireEvent.error(image);
  expect(container.querySelector("img")).toBeNull();
  expect(screen.getByText("external")).toBeInTheDocument();
});

test("unsafe sources cannot become network or file requests", () => {
  for (const href of [
    "https://user:pass@example.com",
    "https://@example.com",
    "https://example..com",
    "https://localhost.localdomain",
    "%2F%2Fexample.com/img",
    "https%3A%2F%2Fexample.com/img",
    "https://localhost",
    "https://api.local",
    "https://127.1",
    "https://0x7f000001",
    "https://[::1]",
    "https://10.0.0.2",
    "https://172.17.1.1",
    "https://192.168.0.1",
    "https://169.254.169.254",
    "https:///example.com",
    "http://example.com",
    "//example.com",
    "file://evil.com/tmp/x",
    "blob:x",
    "data:image/png,x",
    "javascript:alert(1)",
    location.origin + "/api",
  ]) {
    expect(externalImage(href), href).toBeNull();
    expect(localImagePath(href), href).toBeNull();
  }
});

test("the restricted request carries the document and decoded path separately", async () => {
  const { testDevice } = await import("../deviceFixture");
  const fetch = vi.fn(async (_url: string, _init: RequestInit) => png());
  vi.stubGlobal("fetch", fetch);
  const signal = new AbortController().signal;
  const path = localImagePath("%2e%2e/%2e%2e/escape%23one.png")!;
  await testDevice.fileApi.markdownImage("s", "/work/docs/page.md", path, signal);
  const url = new URL(fetch.mock.calls[0][0], location.origin);
  expect(url.pathname).toBe("/api/v1/sessions/s/files/markdown-image");
  expect(Object.fromEntries(url.searchParams)).toEqual({
    document: "/work/docs/page.md",
    path: "../../escape#one.png",
  });
});

test("local documents load linked SVG badges without a click", async () => {
  render(MarkdownFilePreview, {
    props: {
      linkBase: "/tmp/doc.md",
      sessionId: "s",
      content: "[![badge](https://cdn.example.com/x.svg)](https://example.com)",
    },
  });
  const image = await screen.findByAltText("badge");
  expect(image.closest("a")).toHaveAttribute("href", "https://example.com");
  expect(image).toHaveAttribute("src", "https://cdn.example.com/x.svg");
  expect(image).toHaveAttribute("referrerpolicy", "no-referrer");
});
