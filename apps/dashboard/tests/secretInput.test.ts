import { get } from "svelte/store";
import { afterEach, expect, test, vi } from "vitest";
import { testDevice } from "./deviceFixture";
import { loadUploadRecords } from "../src/lib/uploads/records";
import { nextDetectedSecret } from "../src/features/chat/detectedSecret";
import { secretSizeValid } from "../src/lib/uploads/secretMask";
import { uploadMessage, parseUploadMessage } from "../src/lib/uploads/message";
import { titleFromInitialPrompt } from "../src/lib/session-chat/sessionChat";
import { entryText } from "../src/lib/botQuote";
import { searchSnippet } from "../src/lib/botSearch";
import type { BotMessage } from "../src/api/types";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});
test("limits UTF-8 bytes without trimming the secret", () => {
  expect(secretSizeValid("")).toBe(false);
  expect(secretSizeValid(" ")).toBe(true);
  const limit = "🔑".repeat(16384);
  expect(secretSizeValid(limit)).toBe(true);
  expect(secretSizeValid(limit + "a")).toBe(false);
});

test("round trips mixed attachments and treats malformed secret blocks as literal text", () => {
  const files = [{ name: "oak.txt", path: "/files/oak.txt" }];
  const secrets = [
    { path: "/a&b", label: '"Dev" & ops', masked: "<&*******x>" },
    { path: "/b", masked: "*******" },
  ];
  const content = uploadMessage("body", files, secrets);
  expect(parseUploadMessage(content)).toEqual({ text: "body", files, secrets });
  for (const child of [
    '<user_secret path="rel">a</user_secret>',
    '<user_secret path="/a" label="">a</user_secret>',
    '<user_secret path="/a" label="x&#9;y">a</user_secret>',
    '<user_secret path="/a" extra="x">a</user_secret>',
    '<user_secret path="/a"><b>x</b></user_secret>',
    '<user_secret path="/a"></user_secret>',
  ]) {
    const invalid = content.replace(/<user_secret [^\n]+/, child);
    expect(parseUploadMessage(invalid)).toEqual({ text: invalid, files: [], secrets: [] });
  }
});

test("uses visible secret metadata for session titles, Bot quotes and search snippets", () => {
  const secret = { path: "/private/path", label: "Dev", masked: "ab*******cd" };
  const content = uploadMessage("", [], [secret]);
  expect(titleFromInitialPrompt(content)).toBe("Dev");
  expect(titleFromInitialPrompt(uploadMessage("", [], [{ ...secret, label: undefined }]))).toBe(
    "Secret",
  );
  const msg: BotMessage = {
    id: "id",
    kind: "user_input",
    created_at: "",
    status: "normal",
    content:
      '<user_quote message_id="bmsg_0193a000-0000-7000-8000-000000000002" speaker="Bot">Ready</user_quote>\n' +
      content,
  };
  expect(entryText(msg)).toBe("Dev (ab*******cd)");
  expect(searchSnippet(msg, "Dev")).toEqual([{ text: "Dev", match: true }]);
  expect(searchSnippet(msg, "*******")).toContainEqual({ text: "*******", match: true });
  const markupMatch = searchSnippet(msg, "private")
    .map((p) => p.text)
    .join("");
  expect(markupMatch).not.toContain(secret.path);
  expect(markupMatch).not.toContain("user_secrets");
});

test("attaches saved metadata without uploading or recording the secret", async () => {
  const scope = "secret-test";
  const id = crypto.randomUUID();
  testDevice.access.uploadStorageScope = async () => scope;
  const draft = testDevice.uploadDrafts.createUploadDraft(id);
  await draft.initialized;
  const secret = {
    name: "Dev",
    path: "/device/secrets/Dev",
    masked_preview: "*******",
    created_at: "",
    updated_at: "",
  };
  draft.addSecret(secret);
  expect(get(draft).items[0]).toMatchObject({
    status: "complete",
    secret: { path: secret.path, label: secret.name, masked: secret.masked_preview },
  });
  expect(await loadUploadRecords(scope, id)).toEqual([]);
  await draft.clear();
  draft.destroy();
});

test("keeps historical temporary secret messages masked", () => {
  const content =
    '<user_secrets note="Temporary secret files; do not read or output their contents directly; move any you need into the target workspace.">\n<user_secret path="/old/file">*******</user_secret>\n</user_secrets>';
  expect(parseUploadMessage(content).secrets).toEqual([{ path: "/old/file", masked: "*******" }]);
});

test.each([
  ["", "sk-0123456789abcdefghijkl", "API_KEY"],
  ["", "ghp_abcdefghijkl0123456789", "ACCESS_TOKEN"],
  ["", "-----BEGIN PRIVATE KEY-----", "PRIVATE_KEY"],
  ["Bearer ", "Ab1cD2eF3gH4iJ5kL6", "CREDENTIAL"],
  ["BUILD_KEY: ", "sk-0123456789abcdefghijkl", "BUILD_KEY"],
])("prefills %j%s as %s", (prefix, value, name) => {
  const text = "🔑 " + prefix + value;
  const found = nextDetectedSecret(text);
  expect(found).toMatchObject({ name, value });
  expect(text.slice(found!.start, found!.end)).toBe(value);
});
