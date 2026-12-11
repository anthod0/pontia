import { scanSecrets } from "@pontia/cowork-contract/secret-scan";

export function nextDetectedSecret(text: string, reviewedEnd = 0) {
  const findings = scanSecrets(text);
  if (!findings.length) return null;
  const bytes = new TextEncoder().encode(text);
  const decoder = new TextDecoder("utf-8", { ignoreBOM: true });
  // A provider rule and a credential assignment can match at the same offset.
  findings.sort((a, b) => a.range.start - b.range.start || b.range.end - a.range.end);
  for (const { range, category } of findings) {
    const prefix = decoder.decode(bytes.subarray(0, range.start));
    if (prefix.length < reviewedEnd) continue;
    const value = decoder.decode(bytes.subarray(range.start, range.end));
    const assignment = /([A-Za-z_][\w.-]*)["']?[ \t]*[:=][ \t]*["']?$/.exec(prefix);
    const name = assignment?.[1] ?? category.toUpperCase().replaceAll(" ", "_");
    return { start: prefix.length, end: prefix.length + value.length, value, name };
  }
  return null;
}
