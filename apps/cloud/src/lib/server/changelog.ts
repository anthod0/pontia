import { marked, type Token } from "marked";

export function parseReleases(markdown: string) {
  const releases: { version: string; date: string; tokens: Token[] }[] = [];
  let current: (typeof releases)[number] | undefined;

  for (const token of marked.lexer(markdown)) {
    if (token.type === "heading" && token.depth === 2) {
      const match = /^\[([^\]]+)\] - (\d{4}-\d{2}-\d{2})$/.exec(token.text);
      current = match ? { version: match[1], date: match[2], tokens: [] } : undefined;
      if (current) releases.push(current);
    } else if (current) {
      current.tokens.push(token);
    }
  }

  return releases.map(({ version, date, tokens }) => {
    // Relative links in historical notes point into that release's source tree.
    marked.walkTokens(tokens, (token) => {
      if (token.type === "link" && !token.href.startsWith("#")) {
        token.href = new URL(
          token.href,
          `https://github.com/anthod0/pontia/blob/v${version}/`,
        ).href;
      }
    });
    return { version, date, html: marked.parser(tokens) };
  });
}
