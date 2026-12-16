import { expect, test } from "vitest";
import { parseConfig } from "../src/pages/mcp/import";

test("JSONC preserves quoted comment characters and takes precedence over VS Code", () => {
  expect(
    parseConfig(`// settings
 {"servers":{}, "mcpServers":{
 "local":{"command":"run","args":["/* literal */",],"env":{"LANG":"ja"}},
 /* remote */"events":{"transport":"sse","serverUrl":"https://example.org/sse","headers":{"X-ID":"a//b"}},}}`),
  ).toEqual({
    format: "mcpServers JSON",
    servers: [
      {
        name: "local",
        transport: "stdio",
        command: "run",
        args: ["/* literal */"],
        env: { LANG: "ja" },
      },
      {
        name: "events",
        transport: "sse",
        url: "https://example.org/sse",
        headers: { "X-ID": "a//b" },
      },
    ],
  });
});

test("retains VS Code input references", () => {
  expect(
    parseConfig(
      '{"inputs":[{"id":"key"}],"servers":{"search":{"command":"npx","env":{"TOKEN":"${input:key}"}}}}',
    )?.servers[0],
  ).toMatchObject({ name: "search", env: { TOKEN: "${input:key}" } });
});

test("splits OpenCode local argv and retains legacy remote headers", () => {
  expect(
    parseConfig(
      '{"mcp":{"servers":{"foo":{"type":"local","command":["bun","x","a b"],"environment":{"K":"{env:K}"}}}}}',
    )?.servers[0],
  ).toEqual({
    name: "foo",
    transport: "stdio",
    command: "bun",
    args: ["x", "a b"],
    env: { K: "{env:K}" },
  });
  expect(
    parseConfig(
      '{"mcp":{"foo":{"type":"remote","url":"https://foo.test","headers":{"key":"value"}}}}',
    )?.servers[0],
  ).toMatchObject({ transport: "http", headers: { key: "value" } });
});

test.each([
  '// example\n"foo":{"httpUrl":"https://foo.test"},',
  '{"foo":{"type":"streamableHttp","url":"https://foo.test"}}',
  '{"url":"https://foo.test","type":"streamable-http"}',
])("imports remote fragments %s", (text) => {
  expect(parseConfig(text)?.servers).toEqual([
    { name: "foo", url: "https://foo.test", transport: "http", headers: {} },
  ]);
});

test("preserves HTTPS query and derives a name", () => {
  expect(parseConfig(" https://mcp.notion.com/mcp?k=a&v=b ")?.servers[0]).toEqual({
    name: "notion",
    transport: "http",
    url: "https://mcp.notion.com/mcp?k=a&v=b",
    headers: {},
  });
});

test("Claude handles line continuation, repeated headers and quoted names", () => {
  expect(
    parseConfig(
      "claude mcp add -s user -t sse 'my api' https://api.test/sse \\\n -H 'Authorization: Bearer a:b' --header \"X-ID: 123\"",
    )?.servers[0],
  ).toEqual({
    name: "my api",
    transport: "sse",
    url: "https://api.test/sse",
    headers: { Authorization: "Bearer a:b", "X-ID": "123" },
  });
});

test("Claude keeps env assignments and passes through flags after the separator", () => {
  expect(
    parseConfig(
      'claude mcp add --env A="one = two" B=b -e C=c --transport stdio files -- run --env "" a\\ b',
    )?.servers[0],
  ).toEqual({
    name: "files",
    transport: "stdio",
    command: "run",
    args: ["--env", "", "a b"],
    env: { A: "one = two", B: "b", C: "c" },
  });
});

test("Codex remote token is a placeholder", () => {
  expect(
    parseConfig("codex mcp add git --url https://git.test --bearer-token-env-var PAT")?.servers[0],
  ).toEqual({
    name: "git",
    transport: "http",
    url: "https://git.test",
    headers: { Authorization: "Bearer ${PAT}" },
  });
});

test("Codex keeps args and repeated env", () => {
  expect(
    parseConfig("codex mcp add docs --env A=a --env B=b -- npx -y @scope/pkg")?.servers[0],
  ).toEqual({
    name: "docs",
    transport: "stdio",
    command: "npx",
    args: ["-y", "@scope/pkg"],
    env: { A: "a", B: "b" },
  });
});

test.each([
  ["npx", '-y @scope/pkg@latest "two words"', ["-y", "@scope/pkg@latest", "two words"]],
  ["uvx", "--python 3.12 pkg", ["--python", "3.12", "pkg"]],
  ["uvx", "pkg==1.2 --debug", ["pkg==1.2", "--debug"]],
] as const)("derives package names for %s", (command, line, args) => {
  expect(parseConfig(command + " " + line)?.servers[0]).toEqual({
    name: "pkg",
    command,
    args,
    env: {},
    transport: "stdio",
  });
});

test("unwraps direct and JSON mcp-remote with headers and supplied env", () => {
  expect(
    parseConfig('{"command":"mcp-remote","args":["https://mcp.docs.test/api"]}')?.servers[0],
  ).toEqual({ name: "docs", transport: "http", url: "https://mcp.docs.test/api", headers: {} });
  const remote = {
    name: "docs",
    transport: "http",
    url: "https://mcp.docs.test/api",
    headers: { Authorization: "Bearer abc" },
  };
  expect(
    parseConfig('npx -y mcp-remote https://mcp.docs.test/api --header "Authorization: Bearer abc"')
      ?.servers[0],
  ).toEqual(remote);
  expect(
    parseConfig(
      '{"command":"npx","args":["mcp-remote@latest","https://mcp.docs.test/api","--header","Authorization:${AUTH}"],"env":{"AUTH":"Bearer abc"}}',
    )?.servers[0],
  ).toEqual(remote);
});

test.each([
  "",
  "null",
  "[]",
  "{}",
  "{broken",
  "https://",
  "https://foo.test trailing",
  "http://foo.test",
  "https://a:b@foo.test",
  "gemini mcp add foo -- npx abc",
  '[mcp_servers.foo]\ncommand="run"',
  '{"servers":{}}',
  '{"command":[]}',
  '{"command":"run","args":[2]}',
  '{"url":"https://foo.test","headers":{"key":false}}',
  '{"url":"https://foo.test","type":"ws"}',
  "claude mcp add foo --",
  "codex mcp add foo --url https://foo.test -- run",
  "npx -y",
  "uvx 'broken",
  "npx foo && echo bad",
  "claude mcp add foo -H broken https://foo.test",
])("rejects %s", (text) => expect(parseConfig(text)).toBeNull());
