export interface SourceHeader {
  /** The header line exactly as it appears in the message. */
  line: string;
  type: string;
  /** Attributes other than `type`, in header order. */
  attributes: [string, string][];
}

/** Parses the self-closing `<source ... />` line that opens an injected message. */
export function parseSourceHeader(text: string): SourceHeader | null {
  if (!/^<source[ \t]/.test(text)) return null;
  const line = text.split("\n", 1)[0].trimEnd();
  if (!line.endsWith("/>")) return null;
  const xml = new DOMParser().parseFromString(line, "application/xml");
  const element = xml.documentElement;
  if (xml.childNodes.length !== 1 || element.tagName !== "source" || element.hasChildNodes())
    return null;
  const attributes = [...element.attributes]
    .filter((attribute) => attribute.name !== "type")
    .map((attribute): [string, string] => [attribute.name, attribute.value]);
  return { line, type: element.getAttribute("type") ?? "", attributes };
}
