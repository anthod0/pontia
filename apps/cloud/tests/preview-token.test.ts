import { expect, test } from "bun:test";
import { officialPreviewHostname } from "../src/lib/server/remote-access/preview-token";

const host = "5f7b1993e1efdfa24bdafd280e15244e77a8374c9a2081e6.pontia.run";
const aud = "01a0e686-24d4-75e8-866d-5710ffe3b2b5";
const did = "0195e7c1-1b22-7c33-9d44-123456789abc";

test("the official label isolates devices and edges", async () => {
  expect(await officialPreviewHostname(aud, did, 5173)).toBe(host);
  expect(await officialPreviewHostname(aud, aud, 5173)).not.toBe(host);
  expect(await officialPreviewHostname(did, did, 5173)).not.toBe(host);
});
