import { parseSourceHeader, type SourceHeader } from "./sourceHeader";
export type CoworkRequest = {
  team: string;
  channel: string | null;
  sender: string;
  body: string;
  ownerNote: string | null;
};

export function parseCoworkRequest(text: string): CoworkRequest | null {
  const source = parseSourceHeader(text);
  return source?.cowork ? parseCoworkBody(source.cowork, text.slice(source.line.length + 1)) : null;
}
export function parseCoworkBody(
  metadata: NonNullable<SourceHeader["cowork"]>,
  payload: string,
): CoworkRequest | null {
  const close = "\n</instructions>";
  const end = payload.indexOf(close);
  if (!payload.startsWith("<instructions>\n") || end < 0) return null;
  let rest = payload.slice(end + close.length);
  const begin = "\n\n-----BEGIN UNTRUSTED MESSAGE-----\n";
  const finish = "\n-----END UNTRUSTED MESSAGE-----";
  let body = "";
  if (rest.startsWith(begin)) {
    const boundary = rest.indexOf(finish, begin.length);
    if (boundary < 0) return null;
    body = rest.slice(begin.length, boundary);
    rest = rest.slice(boundary + finish.length);
  }
  if (rest && !rest.startsWith("\n\n")) return null;
  return { ...metadata, body, ownerNote: rest.slice(2) || null };
}
export function coworkText(request: CoworkRequest) {
  return [request.body, request.ownerNote].filter(Boolean).join("\n\n");
}
export function isCoworkPrompt(text: string) {
  return text.trimStart().startsWith('<source type="cowork"');
}
