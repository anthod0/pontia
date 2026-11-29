import { expect, test } from "vitest";
import { createApiAccess } from "../../src/modes/public/apiAccess";

test("public API access uses browser credentials without forwarding bearer authentication", () => {
  const { apiCredentials, applyApiAuthentication } = createApiAccess(
    () => null,
    new AbortController(),
    "office-mac",
    undefined,
  );
  const headers = new Headers({ Authorization: "Bearer local-token" });

  expect(applyApiAuthentication(headers)).toBe(true);
  expect(headers.has("Authorization")).toBe(false);
  expect(apiCredentials).toBe("include");
});
