import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import MessageResponse from "../../src/lib/components/ai-elements/message/message-response.svelte";
import MarkdownFilePreview from "../../src/components/chat/MarkdownFilePreview.svelte";
import { encodeCsv } from "../../src/lib/components/ai-elements/message/markdownTable";
import { triggerSave } from "../../src/lib/downloads/save";

vi.mock("../../src/lib/downloads/save", () => ({ triggerSave: vi.fn() }));

const table = "| Name | Value |\n| --- | ---: |\n| one | 1 |";
const download = { name: "Download CSV" };

test("CSV quotes every field and preserves Chinese, punctuation, newlines and empty cells", () => {
  expect(
    encodeCsv([
      ["中文", 'a,"b"'],
      ["line\nnext", ""],
    ]),
  ).toBe('\uFEFF"中文","a,""b"""\r\n"line\nnext",""');
});

test("chat tables download independently with formatted text, breaks and image alt only", async () => {
  const content =
    table +
    "\n\n| **项目** | Value |\n| --- | --- |\n| [docs](https://example.org) | `code`<br>![图](https://example.org/image.png) |";
  const { container } = render(MessageResponse, { props: { markdown: true, content } });
  expect(container.querySelector("tbody td:last-child")).toHaveStyle({ textAlign: "right" });
  const buttons = screen.getAllByRole("button", download);
  expect(buttons).toHaveLength(2);
  expect(
    Array.from(container.querySelectorAll("[data-markdown-table] > table + div > button")),
  ).toEqual(buttons);
  await fireEvent.click(buttons[1]);
  await fireEvent.click(buttons[0]);
  const calls = vi.mocked(triggerSave).mock.calls;
  expect(calls.map(([, name]) => name)).toEqual(["table-2.csv", "table-1.csv"]);
  for (const [index, expected] of [
    '"项目","Value"\r\n"docs","code\n图"',
    '"Name","Value"\r\n"one","1"',
  ].entries()) {
    const blob = calls[index][0];
    expect(blob.type).toBe("text/csv;charset=utf-8");
    const reader = new FileReader();
    const bytes = await new Promise<ArrayBuffer>((resolve) => {
      reader.onload = () => resolve(reader.result as ArrayBuffer);
      reader.readAsArrayBuffer(blob);
    });
    expect(new TextDecoder("utf-8", { ignoreBOM: true }).decode(bytes)).toBe("\uFEFF" + expected);
  }
});

test("pending chat tables stay disabled until streaming ends", async () => {
  const props = { markdown: true, content: table };
  const { rerender } = render(MessageResponse, { props: { ...props, streaming: true } });
  expect(screen.getByRole("button", download)).toBeDisabled();
  await rerender({ ...props, streaming: false });
  expect(screen.getByRole("button", download)).toBeEnabled();
});

test("file preview waits for deferred rows and names downloads after the document", async () => {
  const content = table + "\n| " + "next".repeat(512) + " | 2 |\n| last | 3 |" + "\n\n" + table;
  render(MarkdownFilePreview, { props: { content, linkBase: "/project/报告.v2.md" } });
  expect(screen.getByRole("button", download)).toBeDisabled();
  await waitFor(() => expect(screen.getAllByRole("button", download)[1]).toBeEnabled());
  await fireEvent.click(screen.getAllByRole("button", download)[1]);
  expect(triggerSave).toHaveBeenLastCalledWith(expect.any(Blob), "报告.v2-table-2.csv");
});
