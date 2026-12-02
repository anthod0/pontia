const sensitivePatterns = [
  /-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/i,
  /(?:\/(?:home|Users)\/|[a-z]:[\\/]Users[\\/])[^\s]+/i,
  /\b(?:sk-[\w-]{12,}|gh[pousr]_[\w]{16,}|github_pat_[\w]{16,}|AKIA[A-Z0-9]{16}|AIza[\w-]{35}|xai-[\w-]{16,}|eyJ[\w-]+\.[\w-]+\.[\w-]+)/,
  /\b(?:bearer\s+|(?:api[_-]?key|(?:access[_-]?)?token|secret|password)["']?\s*[:=]\s*["']?)[^\s"']{6,}/i,
];
export function containsSensitiveContent(body: string) {
  return sensitivePatterns.some((pattern) => pattern.test(body));
}
