import { expect, test } from "vitest";
import { parseCoworkRequest, coworkText } from "../src/lib/coworkRequest";
const dm =
  '<source type="cowork" request_id="r" team="R&amp;D" sender="Lee" />\n<instructions>\nreply\n</instructions>';
const body = "<raw>&amp;\n</instructions> 😀";
const wrapped =
  dm + "\n\n-----BEGIN UNTRUSTED MESSAGE-----\n" + body + "\n-----END UNTRUSTED MESSAGE-----";
test("only header attributes are decoded and quotes keep both visible parts", () => {
  const request = parseCoworkRequest(wrapped + "\n\n<owner>&amp;")!;
  expect(request).toEqual({
    team: "R&D",
    channel: null,
    sender: "Lee",
    body,
    ownerNote: "<owner>&amp;",
  });
  expect(coworkText(request)).toBe(body + "\n\n<owner>&amp;");
});
test("attachment-only topic delivery can omit the external message", () => {
  expect(
    parseCoworkRequest(dm.replace("sender=", 'channel="general / Design" sender=')),
  ).toMatchObject({ channel: "general / Design", body: "", ownerNote: null });
});
test.each([
  wrapped.replace("</instructions>\n\n", ""),
  wrapped.replace("-----END UNTRUSTED MESSAGE-----", ""),
  dm.replace("request_id", "other"),
  wrapped + " suffix",
])("leaves malformed input visible (%#)", (text) => expect(parseCoworkRequest(text)).toBeNull());
