import { expect, test } from "bun:test";
import { changelogListing } from "../src/lib/changelog-pagination";
import { parseReleases } from "../src/lib/server/changelog";

test("publishes dated releases with Markdown and release-relative links", () => {
  const releases = parseReleases(`# Changelog

## [Unreleased]

- Pending change.

## [1.1.0] - 2026-11-01

### Added

- See the [guide](docs/guide.md) for \`pontia\`.

## [1.0.0] - 2026-10-01

First release.
`);
  expect(releases.map(({ version, date }) => [version, date])).toEqual([
    ["1.1.0", "2026-11-01"],
    ["1.0.0", "2026-10-01"],
  ]);
  expect(releases[0].html).toContain(
    '<a href="https://github.com/anthod0/pontia/blob/v1.1.0/docs/guide.md">guide</a>',
  );
  expect(releases[0].html).toContain("<code>pontia</code>");
  expect(releases[1].html.trim()).toBe("<p>First release.</p>");
});

const releases = Array.from({ length: 31 }, (_, index) => 31 - index);

test("changelog pages keep release order and include the partial final page", () => {
  expect(changelogListing(releases).releases).toEqual(releases.slice(0, 30));
  expect(changelogListing(releases, "2")).toEqual({
    releases: [1],
    page: 2,
    pageCount: 2,
    start: 31,
    end: 31,
    total: 31,
  });
});

test.each(["0", "1", "02", "2.0", "3", "older"])("rejects invalid changelog page %s", (page) => {
  expect(() => changelogListing(releases, page)).toThrow();
});
