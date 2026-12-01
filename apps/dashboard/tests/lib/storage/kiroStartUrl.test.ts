import { beforeEach, expect, test } from "vitest";
import { rememberKiroIamStartUrl } from "../../../src/lib/storage/kiroStartUrl";

const client = {
  client_type: "acp",
  client_key: "kiro",
};

const method = {
  id: "kiro_device_pro",
};

beforeEach(() => localStorage.clear());

test("Kiro IAM login stores a trimmed non-empty Start URL", () => {
  rememberKiroIamStartUrl(client, method, {
    identity_provider: "  https://d-example.awsapps.com/start  ",
  });

  expect(localStorage.getItem("pontia.kiroIamStartUrl")).toBe(
    "https://d-example.awsapps.com/start",
  );

  rememberKiroIamStartUrl(client, method, { identity_provider: "   " });
  expect(localStorage.getItem("pontia.kiroIamStartUrl")).toBe(
    "https://d-example.awsapps.com/start",
  );
});
