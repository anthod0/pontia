import { expect, test, vi } from "vitest";
import { utils, write } from "@e965/xlsx";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { readPreviewBlob } from "../src/lib/downloads/preview";
import { workbook } from "../src/features/chat/workbook";
import { cleanWordHtml } from "../src/features/chat/word";
import { canPreviewFile } from "../src/components/chat/fileKind";
import OfficePreview from "../src/components/chat/OfficePreview.svelte";

test("binary inspection permits Office previews but keeps archives download-only", () => {
  expect(canPreviewFile("Report.DOCX", true)).toBe(true);
  expect(canPreviewFile("table.xlsx", true)).toBe(true);
  expect(canPreviewFile("notes.txt", true)).toBe(false);
  expect(canPreviewFile("other.zip", true)).toBe(false);
});

test.each([true, false])("cancels oversized previews with declared size %s", async (declared) => {
  const cancel = vi.fn();
  const limit = 25 * 1024 * 1024;
  const response = new Response(
    new ReadableStream({
      start(controller) {
        if (!declared) {
          controller.enqueue(new Uint8Array(limit));
          controller.enqueue(new Uint8Array(1));
        }
      },
      cancel,
    }),
    { headers: declared ? { "Content-Length": String(limit + 1) } : {} },
  );
  expect(await readPreviewBlob(response)).toBeNull();
  expect(cancel).toHaveBeenCalledOnce();
});

test("Word allows formatting without scripts, active links or embedded resources", () => {
  expect(
    cleanWordHtml(
      '<p onclick="alert(1)" style="color:red"><strong>Hello</strong><a href="javascript:alert(1)"> world</a><img src="https://example.org/photo"><script>alert(1)</script></p>',
    ),
  ).toBe("<p><strong>Hello</strong> world</p>");
});

test("corrupt XLSX cannot silently open as a text spreadsheet", () => {
  expect(() => workbook(new TextEncoder().encode("not an XLSX").buffer)).toThrow();
});

test("limits sparse worksheet ranges and switches read-only sheets", async () => {
  const book = utils.book_new();
  utils.book_append_sheet(book, utils.aoa_to_sheet([["<b>One</b>"]]), "First");
  utils.book_append_sheet(book, utils.aoa_to_sheet([["Two"]]), "Second");
  const large = utils.aoa_to_sheet([["Start"]]);
  large["!ref"] = "A1:BA210";
  utils.book_append_sheet(book, large, "Large");
  const document = workbook(write(book, { type: "array", bookType: "xlsx" }));
  const sheet = document.sheet("Large");
  expect(sheet.rowCount).toBe(210);
  expect(sheet.columnCount).toBe(53);
  expect(sheet.rows).toHaveLength(200);
  expect(sheet.columns).toHaveLength(50);
  render(OfficePreview, { document });
  expect(screen.getByText("<b>One</b>")).toBeVisible();
  await fireEvent.click(screen.getByRole("tab", { name: "Second" }));
  expect(await screen.findByText("Two")).toBeVisible();
});
