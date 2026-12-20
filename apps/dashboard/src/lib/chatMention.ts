import type { Bot } from "../api/types";
import { Lexer } from "marked";

export interface ChatMention {
  kind: "bot" | "topic";
  name: string;
  bot?: Pick<Bot, "name" | "avatar_shape" | "avatar_color">;
}

export const chatMentionContext = Symbol("chat-mentions");

export function canMention(name: string) {
  return name.length > 0 && name === name.trim() && !/[[\]\r\n]/.test(name);
}

export function readMention(source: string, code = Lexer.rules.inline.normal.code.exec(source)) {
  const content = code ? code[2] : source;
  const match = /^\[(bot|topic):([^[\]\r\n]+)\](?!\()/.exec(content);
  if (!match || (code && match[0] !== content) || !canMention(match[2])) return;
  return { raw: code?.[0] ?? match[0], kind: match[1] as ChatMention["kind"], name: match[2] };
}

export function plainMentionParts(
  text: string,
  { inlineCode = false } = {},
): (string | ChatMention)[] {
  if (!text.includes("[bot:") && !text.includes("[topic:")) return [text];
  const parts: (string | ChatMention)[] = [];
  // Keep the original text, skipping entire code blocks and mixed code spans.
  const { block, inline } = Lexer.rules;
  const tokens = /^ {0,3}(?:`{3,}|~{3,})|^(?: {4}| {0,3}\t)|`+|\\[[`]|\[(?:bot|topic):/gm;
  let start = 0;
  let token;
  while ((token = tokens.exec(text))) {
    const source = text.slice(token.index);
    if (token.index === 0 || text[token.index - 1] === "\n") {
      const blockCode = block.normal.fences.exec(source) ?? block.normal.code.exec(source);
      if (blockCode) {
        tokens.lastIndex = token.index + blockCode[0].length;
        continue;
      }
    }
    const code = inline.normal.code.exec(source);
    if (code) {
      tokens.lastIndex = token.index + code[0].length;
      if (!inlineCode) continue;
    }
    const mention = readMention(source, code);
    if (!mention) continue;
    parts.push(text.slice(start, token.index), mention);
    start = token.index + mention.raw.length;
    tokens.lastIndex = start;
  }
  parts.push(text.slice(start));
  return parts;
}
