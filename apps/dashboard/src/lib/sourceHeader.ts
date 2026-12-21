export interface SourceHeader {
  /** The header line exactly as it appears in the message. */
  line: string;
  type: string;
  senderBotId: string | null;
  triggerName?: string;
  triggerId?: string;
  cowork?: { team: string; sender: string; channel: string | null };
  senderName: string | null;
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
  const triggerName = element.getAttribute("trigger_name");
  const triggerId = element.getAttribute("trigger_id");
  const team = element.getAttribute("team"),
    sender = element.getAttribute("sender"),
    channel = element.getAttribute("channel");
  const cowork =
    element.getAttribute("type") === "cowork" &&
    element.getAttribute("request_id") &&
    team &&
    sender &&
    channel !== ""
      ? { team, sender, channel }
      : null;
  return {
    ...(cowork ? { cowork } : {}),
    line,
    ...(triggerName ? { triggerName } : {}),
    ...(triggerId ? { triggerId } : {}),
    type: element.getAttribute("type") ?? "",
    senderBotId: element.getAttribute("sender_bot_id"),
    senderName: element.getAttribute("sender_name"),
  };
}
