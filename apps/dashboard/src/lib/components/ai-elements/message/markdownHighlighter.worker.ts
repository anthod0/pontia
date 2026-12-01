import { highlightMarkdownCode } from "./markdownHighlighter";

self.onmessage = (event: MessageEvent<{ id: number; code: string; language: string }>) => {
  const { id, code, language } = event.data;
  self.postMessage({ id, html: highlightMarkdownCode(code, language) });
};
