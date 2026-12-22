import { expect, test, vi } from "vitest";
import { readTextPreview, textFileLanguage } from "../src/lib/downloads/textPreview";

const FILE_PREVIEW_LIMIT = 5 * 1024 * 1024;

test("decodes UTF-8 characters split across network chunks and preserves whitespace", async () => {
  const content = "\t你好\nconst x = '🌍';\n";
  const bytes = new TextEncoder().encode(content);
  const response = new Response(
    new ReadableStream({
      start(controller) {
        for (const byte of bytes) controller.enqueue(new Uint8Array([byte]));
        controller.close();
      },
    }),
  );
  expect(await readTextPreview(response)).toBe(content);
});

test.each([true, false])(
  "rejects oversized text and cancels the response (known size: %s)",
  async (known) => {
    const cancel = vi.fn();
    const response = new Response(
      new ReadableStream({
        start(controller) {
          controller.enqueue(new Uint8Array(FILE_PREVIEW_LIMIT + 1));
        },
        cancel,
      }),
      { headers: known ? { "Content-Length": String(FILE_PREVIEW_LIMIT + 1) } : {} },
    );
    await expect(readTextPreview(response)).rejects.toThrow();
    expect(cancel).toHaveBeenCalled();
  },
);

test("accepts text at the five MiB preview limit", async () => {
  const content = "x".repeat(FILE_PREVIEW_LIMIT);
  expect(await readTextPreview(new Response(content))).toBe(content);
});

test("rejects NUL bytes", async () => {
  await expect(readTextPreview(new Response(new Uint8Array([0, 1])))).rejects.toThrow();
});

test("replaces invalid and incomplete UTF-8 in logs", async () => {
  expect(await readTextPreview(new Response(new Uint8Array([0xff, 65, 0xe4, 0xbd])))).toBe("�A�");
});

test("accepts an empty file", async () => {
  expect(await readTextPreview(new Response(""))).toBe("");
});

test.each(["article.mdx", "article.SVX"])("classifies %s as Markdown", (path) => {
  expect(textFileLanguage(path)).toBe("markdown");
});

test.each(["logo.SVG", "index.html", "page.HTM"])(
  "%s accepts a declared size up to 25 MiB",
  async (path) => {
    const response = (size: number) =>
      new Response("content", { headers: { "Content-Length": String(size) } });
    await expect(readTextPreview(response(25 * 1024 * 1024), path)).resolves.toBe("content");
    await expect(readTextPreview(response(25 * 1024 * 1024 + 1), path)).rejects.toMatchObject({
      reason: "tooLarge",
    });
  },
);

test("enforces the HTML limit across chunks without a declared size", async () => {
  const chunk = new Uint8Array(FILE_PREVIEW_LIMIT).fill(65);
  const response = new Response(
    new ReadableStream({
      start(controller) {
        for (let i = 0; i < 5; i++) controller.enqueue(chunk);
        controller.enqueue(new Uint8Array([65]));
        controller.close();
      },
    }),
  );
  await expect(readTextPreview(response, "page.html")).rejects.toMatchObject({
    reason: "tooLarge",
  });
});
