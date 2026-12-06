import { expect, test } from "bun:test";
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
