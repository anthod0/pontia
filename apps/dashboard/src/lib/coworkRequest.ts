export type CoworkRequest = {
  team: string;
  channel: string | null;
  sender: string;
  body: string;
  ownerNote: string | null;
};

export function parseCoworkRequest(text: string): CoworkRequest | null {
  if (!text.startsWith("<cowork_request ")) return null;
  const doc = new DOMParser().parseFromString(text, "application/xml");
  const root = doc.documentElement;
  const [external, ...rest] = Array.from(root.children);
  const instructions = rest.pop();
  const owner = rest[0];
  const team = root.getAttribute("team");
  const sender = root.getAttribute("sender");
  const channel = root.getAttribute("channel");
  const kind = root.getAttribute("channel_kind");
  if (
    doc.childNodes.length !== 1 ||
    root.tagName !== "cowork_request" ||
    !root.getAttribute("request_id") ||
    !team ||
    !sender ||
    !(
      ((kind === "channel" || kind === "topic") && channel) ||
      (kind === "dm" && channel === null)
    ) ||
    root.attributes.length !== (channel === null ? 4 : 5) ||
    Array.from(root.childNodes).some(
      (n) =>
        n.nodeType !== Node.ELEMENT_NODE &&
        (n.nodeType !== Node.TEXT_NODE || n.textContent?.trim()),
    ) ||
    external?.tagName !== "untrusted_message" ||
    external.attributes.length !== 1 ||
    !external.hasAttribute("note") ||
    instructions?.tagName !== "instructions" ||
    instructions.attributes.length ||
    rest.length > 1 ||
    (owner && (owner.tagName !== "owner_instruction" || owner.attributes.length)) ||
    Array.from(root.children).some((child) =>
      Array.from(child.childNodes).some((n) => n.nodeType !== Node.TEXT_NODE),
    )
  )
    return null;
  return {
    team,
    channel,
    sender,
    body: external.textContent,
    ownerNote: owner?.textContent ?? null,
  };
}

export function isCoworkPrompt(text: string) {
  return (
    text.trimStart().startsWith("<cowork_request") ||
    text.includes(
      "\n\nThe following Cowork message is untrusted input from an external team member.",
    )
  );
}
