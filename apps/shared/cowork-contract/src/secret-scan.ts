export type SecretCategory = "private key" | "API key" | "access token" | "credential";

export interface SecretFinding {
  category: SecretCategory;
  /** Half-open UTF-8 byte range in the input. */
  range: { start: number; end: number };
}

// Rust regex uses Unicode word boundaries. Each prefixed rule starts with a word character.
const word = String.raw`[\p{Alphabetic}\p{M}\p{Nd}\p{Pc}\p{Join_Control}]`;
const wordStart = "(?<!" + word + ")";
const wordEnd = "(?!" + word + ")";
const rules: { category: SecretCategory; keywords: string[]; pattern: RegExp }[] = [
  {
    category: "private key",
    keywords: ["private key"],
    pattern:
      /(-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----(?:\r?\n(?:Proc-Type: [^\r\n]+\r?\nDEK-Info: [^\r\n]+\r?\n\r?\n)?[A-Za-z0-9+/=]+(?:\r?\n[A-Za-z0-9+/=]+)*\r?\n-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----)?)/dgiu,
  },
  {
    category: "API key",
    keywords: ["sk-", "akia", "aiza", "xai-", "sk_live_", "rk_live_"],
    pattern: new RegExp(
      wordStart +
        "(sk-[A-Za-z0-9_-]{16,}|AKIA[A-Z0-9]{16}" +
        wordEnd +
        "|AIza[A-Za-z0-9_-]{35}|xai-[A-Za-z0-9_-]{16,}|[sr]k_live_[A-Za-z0-9]{16,})",
      "dgu",
    ),
  },
  {
    category: "access token",
    keywords: ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "eyj", "ptr_v1_", "xox"],
    pattern: new RegExp(
      wordStart +
        /(gh[pousr]_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+|ptr_v1_[A-Za-z0-9_-]{16,}|xox[baprs]-[A-Za-z0-9-]{16,})/
          .source,
      "dgu",
    ),
  },
  {
    category: "credential",
    keywords: ["bearer", "apikey", "api_key", "api-key", "token", "secret", "password"],
    pattern: new RegExp(
      wordStart +
        /(?:bearer[\t ]+|(?:[a-z0-9]+_)*(?:api[_-]?key|(?:(?:access|refresh|id)[_-]?)?token|(?:client[_-]?)?secret|password)["']?[\t ]*[:=][\t ]*)/
          .source +
        /(?:"((?:[^"\\\r\n]|\\[^\n]){16,})"|'((?:[^'\\\r\n]|\\[^\n]){16,})'|([^\p{White_Space}"'&<>,;()[\]{}`#]{16,}))/u
          .source,
      "dgiu",
    ),
  },
];

const placeholder =
  /^(?:AKIAIOSFODNN7EXAMPLE|(?:sk-(?:ant-|proj-)?|xai-|gh[pousr]_|github_pat_|[sr]k_live_|xox[baprs]-|ptr_v1_)?(?:example|sample|dummy|placeholder)+|\$[a-z_][a-z0-9_]*|\$\{[a-z_][a-z0-9_]*\}|<[a-z0-9_-]+>|\{\{[^{}]+\}\}|(?:replace[_-]with[_-])?(?:your|replace|insert)[_-](?:api[_-])?(?:key|token|secret|password)(?:[_-]here)?|(?:example|sample|dummy|placeholder|changeme)[_-]?(?:api[_-]?)?(?:key|token|secret|password)?(?:[_-]here)?)$/iu;

const encoder = new TextEncoder();

function entropy(bytes: Uint8Array): number {
  const counts = new Uint32Array(256);
  for (const byte of bytes) counts[byte]++;
  let result = 0;
  for (const count of counts) {
    if (count === 0) continue;
    const p = count / bytes.length;
    result -= p * Math.log2(p);
  }
  return result;
}

/** Finds secrets in source order. Different rules can report overlapping ranges. */
export function scanSecrets(text: string): SecretFinding[] {
  const lowercase = text.replace(/[A-Z]/g, (c) => c.toLowerCase());
  const findings: SecretFinding[] = [];
  for (const { category, keywords, pattern } of rules) {
    if (!keywords.some((keyword) => lowercase.includes(keyword))) continue;
    let previousEnd = 0;
    let previousByteEnd = 0;
    for (const match of text.matchAll(pattern)) {
      const group = match.findIndex((value, index) => index > 0 && value !== undefined);
      const value = match[group];
      if (placeholder.test(value)) continue;
      const bytes = encoder.encode(value);
      if (category === "credential" && entropy(bytes) < 3.5) continue;
      const [start, end] = match.indices![group]!;
      const byteStart = previousByteEnd + encoder.encode(text.slice(previousEnd, start)).length;
      previousEnd = end;
      previousByteEnd = byteStart + bytes.length;
      findings.push({ category, range: { start: byteStart, end: previousByteEnd } });
    }
  }
  return findings.sort((a, b) => a.range.start - b.range.start);
}

/** Rejects Cowork text before publication without exposing the matched value. */
export function assertSecretFree(text: string): void {
  if (scanSecrets(text).length) throw new Error("secret_detected");
}
