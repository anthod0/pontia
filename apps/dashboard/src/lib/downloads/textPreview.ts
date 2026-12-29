import { responseSize } from "./save";
import { IMAGE_PREVIEW_LIMIT } from "./preview";

export function textPreviewLimit(path: string): number {
  return usesPreviewFrame(path) ? IMAGE_PREVIEW_LIMIT : 5 * 1024 * 1024;
}

export class TextPreviewError extends Error {
  constructor(readonly reason: "tooLarge" | "notText") {
    super(reason === "tooLarge" ? "Text preview limit exceeded" : "File is not UTF-8 text");
  }
}

export async function readTextPreview(
  response: Response,
  path = "",
  preserveBOM = false,
): Promise<string> {
  const limit = textPreviewLimit(path);
  if ((responseSize(response) ?? 0) > limit) {
    await response.body?.cancel();
    throw new TextPreviewError("tooLarge");
  }
  if (!response.body) return "";
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { ignoreBOM: preserveBOM });
  let received = 0;
  let text = "";
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        text += decoder.decode();
        break;
      }
      received += value.byteLength;
      if (received > limit) throw new TextPreviewError("tooLarge");
      if (value.includes(0)) throw new TextPreviewError("notText");
      text += decoder.decode(value, { stream: true });
    }
    return text;
  } finally {
    await reader.cancel();
    reader.releaseLock();
  }
}

const languages: Record<string, string> = {
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  ts: "typescript",
  mts: "typescript",
  cts: "typescript",
  jsx: "jsx",
  tsx: "tsx",
  py: "python",
  rs: "rust",
  go: "go",
  java: "java",
  c: "c",
  h: "c",
  cpp: "cpp",
  hpp: "cpp",
  cc: "cpp",
  rb: "ruby",
  sh: "bash",
  bash: "bash",
  zsh: "bash",
  json: "json",
  yaml: "yaml",
  yml: "yaml",
  toml: "toml",
  html: "html",
  htm: "html",
  css: "css",
  xml: "xml",
  svg: "xml",
  sql: "sql",
  svelte: "svelte",
  md: "markdown",
  mdx: "markdown",
  markdown: "markdown",
  svx: "markdown",
};

export function textFileLanguage(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  return languages[name.slice(name.lastIndexOf(".") + 1)] ?? "text";
}

export function usesPreviewFrame(name: string): boolean {
  return /\.(?:html?|svg)$/i.test(name);
}
