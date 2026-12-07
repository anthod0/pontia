import { expect, test } from "bun:test";
import { scanSecrets, type SecretCategory } from "@pontia/cowork-contract/secret-scan";

const hexSequence = ["01234567", "89abcdef"].join("");
const opensshHeader = ["-----BEGIN ", "OPENSSH PRIVATE KEY-----"].join("");
const privateKeyHeader = ["-----BEGIN ", "PRIVATE KEY-----"].join("");
const exampleUuid = ["01234567", "89ab", "7cde", "8fab", "0123456789ab"].join("-");
const awsKey = ["AKIA", "0123456789", "ABCDEF"].join("");

const providerCases: [SecretCategory, string][] = [
  ["private key", opensshHeader],
  ["private key", privateKeyHeader],
  [
    "private key",
    [privateKeyHeader, "\nABCDEFGHIJKLMQ==\n", "-----END ", "PRIVATE KEY-----"].join(""),
  ],
  [
    "private key",
    [
      "-----begin ",
      "RSA private key-----",
      "\r\nProc-Type: 4,ENCRYPTED\r\nDEK-Info: example\r\n\r\n",
      "ABC=\r\n",
      "-----end ",
      "RSA private key-----",
    ].join(""),
  ],
  ["API key", ["sk-", "proj-", "0123456789_", "aBcDeFgHiJ-kLmNoPqRsT"].join("")],
  ["API key", ["sk-", "ant-api03-", "0123456789_", "aBcDeFgHiJ-kLmNoP"].join("")],
  ["API key", awsKey],
  ["API key", ["AIza", "0123456789", "aBcDeFgHiJkLmNoPqRsTuVwXy"].join("")],
  ["API key", ["xai-", "0123456789", "aBcDeFgHiJ"].join("")],
  ["API key", ["sk_live_", "0123456789", "aBcDeFgHiJkLmN"].join("")],
  ["API key", ["rk_live_", "0123456789", "aBcDeFgHiJkLmN"].join("")],
  ...["ghp_", "gho_", "ghu_", "ghs_", "ghr_"].map((prefix): [SecretCategory, string] => [
    "access token",
    [prefix, "0123456789", "aBcDeFgHiJkLmNoPqRsTuVwXyZ"].join(""),
  ]),
  ["access token", ["github_pat_", "ABCDEFG_", "0123456789", "aBcDeFgHiJkLmN"].join("")],
  ["access token", ["xoxb-", "123456789012-", "987654321098-", "aBcDeFgHiJkLmNo"].join("")],
  ["access token", ["eyJ", "ABCDEFGHIJKLMNOP.", "abcdefghijklmnop.", "0123456789-abcdef"].join("")],
  [
    "access token",
    ["ptr_v1_", exampleUuid, "_0123456789", "aBcDeFgHiJkLmNoPqRsTuVwXyZ-ABCDEF"].join(""),
  ],
];

test.each(providerCases)("finds the full %s in UTF-8 text", (category, value) => {
  expect(scanSecrets("日志 «" + value + "».")).toEqual([
    { category, range: { start: 9, end: 9 + value.length } },
  ]);
});

test.each([
  ["Authorization: bEaReR ", hexSequence, "\n"],
  ["?token=", hexSequence, "&page=1"],
  ["export MY_API_KEY=", hexSequence, ";"],
  ['{"client_secret": "', ["0123!4567", "&89ab#cdef"].join(""), '"}'],
  ["password: '", ["0123+4567 ", "89ab%cdé#ef&gh"].join(""), "'"],
  ['{"api_key": "', ['0123456\\"', "789abcdef"].join(""), '"}'],
])("excludes delimiters for %s", (prefix, value, suffix) => {
  expect(scanSecrets(prefix + value + suffix)).toEqual([
    {
      category: "credential",
      range: { start: prefix.length, end: prefix.length + new TextEncoder().encode(value).length },
    },
  ]);
});

test.each([
  ["token: ", "str", "ing"].join(""),
  ["export API_KEY=", "exam", "ple"].join(""),
  ["sk-", "example", "example", "example"].join(""),
  ["token=", "github_pat_", "example", "example", "example"].join(""),
  ["Bearer ", "$", "TOKEN"].join(""),
  ["Bearer ", "authen", "tication"].join(""),
  ["TOKEN=", "***", "***"].join(""),
  ["?token=", "exam", "ple"].join(""),
  ["password=", "aaaaaaaaaa", "aaaaaaaaaa"].join(""),
  ["token=", "your-", "api-key-here"].join(""),
  ['secret="<', "your-", 'secret-here>"'].join(""),
  ["Bearer $", "MY_GENERATED_", "API_CREDENTIAL"].join(""),
  ["api_key=", "AKIA", "IOSFODNN7", "EXAMPLE"].join(""),
  exampleUuid,
  ["sha256: ", hexSequence.repeat(4)].join(""),
  "Rotate the API key before the token expires.",
  ["token=", "01234567", "89abcde"].join(""),
  ["界sk-", hexSequence].join(""),
  [awsKey, "界"].join(""),
  ["SK-", hexSequence].join(""),
  ["token=", "01234567", "89abcde", "\u0085", "f"].join(""),
  ["token='", "😀😃😄😁😆😅😂🤣", "😊😇🙂🙃😉😌😍", "'"].join(""),
])("ignores %s", (text) => {
  expect(scanSecrets(text)).toEqual([]);
});

test("returns only labels and byte ranges, including overlapping matches in source order", () => {
  const apiKey = ["sk-", "proj-", hexSequence].join("");
  const token = ["github_pat_", hexSequence].join("");
  const findings = scanSecrets("🙂 token=" + apiKey + "\n" + opensshHeader + "\n" + token);
  expect(findings).toEqual([
    { category: "API key", range: { start: 11, end: 35 } },
    { category: "credential", range: { start: 11, end: 35 } },
    { category: "private key", range: { start: 36, end: 71 } },
    { category: "access token", range: { start: 72, end: 99 } },
  ]);
});

test("applies the inclusive 3.5-bit entropy cutoff and tracks later byte ranges", () => {
  const atCutoff = ["aabbccdd", "12345678"].join("");
  const belowCutoff = ["aabbccdd", "e123456e"].join("");
  expect(scanSecrets(`token=${atCutoff} 口 token=${belowCutoff} 🙂 token=${hexSequence}`)).toEqual([
    { category: "credential", range: { start: 6, end: 22 } },
    { category: "credential", range: { start: 61, end: 77 } },
  ]);
});
