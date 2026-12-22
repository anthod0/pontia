export function encodeCsv(rows: string[][]): string {
  return (
    "\uFEFF" +
    rows.map((row) => row.map((value) => `"${value.replaceAll('"', '""')}"`).join(",")).join("\r\n")
  );
}

function cellText(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return node.textContent ?? "";
  if (!(node instanceof Element) || node.getAttribute("aria-hidden") === "true") return "";
  if (node.tagName === "BR") return "\n";
  if (node.tagName === "IMG") return node.getAttribute("alt") ?? "";
  // Image placeholders can also contain a hostname and a load button.
  const alt = node.getAttribute("data-markdown-image-alt");
  if (alt !== null) return alt;
  if (node.tagName === "BUTTON") return "";
  return Array.from(node.childNodes, cellText).join("");
}

export function tableCsv(table: HTMLTableElement): Blob {
  const rows = Array.from(table.rows, (row) => Array.from(row.cells, cellText));
  return new Blob([encodeCsv(rows)], { type: "text/csv;charset=utf-8" });
}
