import type { ManagedFileChange } from "../../../api/types";
import type { GitDiffContent } from "../../../components/chat/git/gitChanges";

export function fileDiff(change: ManagedFileChange): GitDiffContent {
  const hunks: GitDiffContent["hunks"] = [];
  if (!change.diff) return { binary: false, truncated: false, hunks };
  const lines = change.diff.replaceAll("\r\n", "\n").replace(/\n$/, "").split("\n");
  const first = lines[0]!;
  const patch =
    /^(?:diff --git |@@ -\d+|\*\*\* (?:Begin Patch|Add File:|Delete File:))/.test(first) ||
    (first.startsWith("--- ") && lines[1]?.startsWith("+++ "));
  const raw = change.operation !== "update" && !patch;
  let old: number | null = null;
  let next: number | null = null;
  let hunk: GitDiffContent["hunks"][number] | undefined;
  for (const line of lines) {
    if (!raw && line.startsWith("@@")) {
      const range = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      old = range ? Number(range[1]) : null;
      next = range ? Number(range[2]) : null;
      hunk = { header: line, lines: [] };
      hunks.push(hunk);
      continue;
    }
    if (
      !raw &&
      (/^(?:diff --git |index |\*\*\* |\\ No newline)/.test(line) ||
        (!hunk && /^(?:--- |\+\+\+ )/.test(line)))
    )
      continue;
    if (!hunk) {
      hunk = { header: "", lines: [] };
      hunks.push(hunk);
    }
    const kind = raw
      ? change.operation === "add"
        ? "add"
        : "delete"
      : line.startsWith("+")
        ? "add"
        : line.startsWith("-")
          ? "delete"
          : "context";
    hunk.lines.push({
      kind,
      old: kind === "add" ? null : old,
      new: kind === "delete" ? null : next,
      text: raw ? line : line.replace(/^[ +-]/, ""),
    });
    if (old !== null && kind !== "add") old++;
    if (next !== null && kind !== "delete") next++;
  }
  return { binary: false, truncated: false, hunks };
}

export function searchResults(text: string) {
  const match = /^Links:[ \t]*(\[.*\])[ \t]*\r?$/m.exec(text);
  if (!match) return null;
  try {
    const values = JSON.parse(match[1]!);
    if (!Array.isArray(values)) return null;
    const links = [];
    for (const value of values) {
      if (typeof value?.title !== "string" || typeof value.url !== "string") return null;
      const url = new URL(value.url);
      if (url.protocol !== "https:" && url.protocol !== "http:") return null;
      links.push({ title: value.title, href: url.href, domain: url.hostname });
    }
    return { links, summary: text.slice(match.index + match[0].length).trim() };
  } catch {
    return null;
  }
}

export function fallbackResult(raw: string) {
  let text = raw;
  try {
    let value = JSON.parse(raw);
    if (
      Array.isArray(value) &&
      value.length &&
      value.every((x) => x?.type === "text" && typeof x.text === "string")
    ) {
      text = value.map((x) => x.text).join("\n\n");
      value = JSON.parse(text);
    }
    return { text: JSON.stringify(value, null, 2), json: true };
  } catch {
    return { text, json: false };
  }
}

export function numberedCode(source: string, start: number, edit: boolean) {
  const numbered = /^\s*(\d+)(?:→|\t)(.*)$/;
  const lines = source.replaceAll("\r\n", "\n").replace(/\n$/, "").split("\n");
  const first = edit ? lines.findIndex((line) => numbered.test(line)) : 0;
  const offset = first < 0 ? lines.length : first;
  const rows = lines.slice(offset).map((line, index) => {
    const match = numbered.exec(line);
    return { number: match ? Number(match[1]) : start + index, text: match ? match[2]! : line };
  });
  return { intro: lines.slice(0, offset).join("\n"), rows };
}
