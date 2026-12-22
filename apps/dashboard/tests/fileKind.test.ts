import { expect, test } from "vitest";
import { canPreviewFile } from "../src/components/chat/fileKind";

test.each([
  "report.docx",
  "sheet.XLSX",
  "notes.md",
  "demo.mp4",
  "voice.mp3",
  "article.mdx",
  "article.svx",
  "build.log",
  "data.json",
  "config.YAML",
  "table.csv",
  "logo.svg",
  "main.rs",
  "Makefile",
  "LICENSE",
  "archive.unknown",
])("%s opens in the preview panel", (name) => expect(canPreviewFile(name)).toBe(true));

test.each([
  "paper.pdf",
  "demo.mkv",
  "demo.avi",
  "bundle.zip",
  "report.doc",
  "sheet.xls",
  "slides.pptx",
  "photo.png",
])("%s does not open in the preview panel", (name) => expect(canPreviewFile(name)).toBe(false));
