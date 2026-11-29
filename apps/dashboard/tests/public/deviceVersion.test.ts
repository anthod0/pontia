import { expect, test } from "vitest";
import { readDeviceVersion, versionNotice } from "../../src/modes/public/deviceVersion";

test.each([
  ["1.0.10", "1.0.9", "refresh"],
  ["1.0.0-rc.2", "1.0.0-rc.10", "update"],
  ["1.0.0", "1.0.0+build.12", undefined],
  ["1.0.0", "1.0.0", undefined],
  ["development", "1.0.0", undefined],
  [null, "development", undefined],
] as const)("compares %s with dashboard %s", (device, target, expected) => {
  expect(versionNotice(device, target)).toBe(expected);
});

test.each([
  [404, "update"],
  [401, undefined],
  [503, undefined],
] as const)("handles a device returning HTTP %i", async (status, expected) => {
  const version = await readDeviceVersion(async () => new Response(null, { status }));
  expect(versionNotice(version === null ? null : version?.version, "1.0.0")).toBe(expected);
});
