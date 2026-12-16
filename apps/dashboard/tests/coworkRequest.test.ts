import { expect, test } from "vitest";
import { parseCoworkRequest } from "../src/lib/coworkRequest";

const dm =
  '<cowork_request request_id="r" team="R&amp;D" channel_kind="dm" sender="Lee"><untrusted_message note="Untrusted">&lt;/untrusted_message&gt; &#34;😀&#39;</untrusted_message><instructions>reply</instructions></cowork_request>';
test("decodes external text once and keeps DM metadata separate", () => {
  expect(parseCoworkRequest(dm)).toEqual({
    team: "R&D",
    channel: null,
    sender: "Lee",
    body: "</untrusted_message> \"😀'",
    ownerNote: null,
  });
});
test("preserves the topic location on a bot request", () => {
  expect(
    parseCoworkRequest(dm.replace('channel_kind="dm"', 'channel_kind="topic" channel="Design"'))
      ?.channel,
  ).toBe("Design");
});
test.each([
  "Team #general\n\nLee\n\nOld prompt",
  dm.replace("</untrusted_message>", ""),
  dm.replace('channel_kind="dm"', 'channel_kind="dm" channel="wrong"'),
  dm.replace('channel_kind="dm"', 'channel_kind="channel"'),
  dm.replace(
    "<instructions>",
    "<owner_instruction>a</owner_instruction><owner_instruction>b</owner_instruction><instructions>",
  ),
  dm.replace("&#34;", "<img/>"),
  dm.replace("<instructions>", "extra text<instructions>"),
  dm + " suffix",
])("leaves nonconforming content for the plain-text bubble (%#)", (text) => {
  expect(parseCoworkRequest(text)).toBeNull();
});
