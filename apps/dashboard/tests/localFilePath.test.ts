import { expect, test } from "vitest";
import { resolveLocalFileLink } from "../src/lib/downloads/localFilePath";

test.each([
  ["file:///repo/foo.svx#L10-L20", "/repo/foo.svx", null],
  ["file://localhost/repo/%E4%B8%AD%20one.md#%E7%AB%A0", "/repo/中 one.md", "章"],
  ["FILE://LOCALHOST/repo/code.ts:12:3", "/repo/code.ts", null],
])("resolves local file URL %s", (href, path, anchor) => {
  expect(resolveLocalFileLink(href)).toEqual({ path, anchor });
});

test.each([
  "file://evil.com/repo/foo.svx",
  "file://localhost@evil.com/foo",
  "file:relative",
  "file:////evil.com/foo",
  "file:///repo/%zz",
  "javascript:alert(1)",
  "data:text/plain,secret",
])("rejects %s even with a workspace", (href) => {
  expect(resolveLocalFileLink(href, "/repo/")).toBeNull();
});

test.each([
  ["/tmp/reports/", "/tmp/reports"],
  ["file:///tmp/report.zip/", "/tmp/report.zip"],
  ["assets/", "/repo/assets"],
  ["/", "/"],
])("resolves folder link %s", (href, path) => {
  expect(resolveLocalFileLink(href, "/repo/")).toEqual({ path, anchor: null });
});

test.each(["//evil/path/", "file://evil/path/", "/%2Fevil/", "/%5Cevil/"])(
  "rejects remote folder %s",
  (href) => {
    expect(resolveLocalFileLink(href, "/repo/")).toBeNull();
  },
);
