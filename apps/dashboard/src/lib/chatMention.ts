import type { BotAvatarColor, BotAvatarShape } from "../api/types";
import { Lexer } from "marked";

export interface ChatMention {
  kind: "bot" | "topic";
  name: string;
  shape?: BotAvatarShape;
  color?: BotAvatarColor;
}

export const chatMentionContext = Symbol("chat-mentions");

export function canMention(name: string) {
  return name.length > 0 && name === name.trim() && !/[[\]\r\n]/.test(name);
}

export function readMention(source: string) {
  const match = /^\[(bot|topic):([^[\]\r\n]+)\](?!\()/.exec(source);
  if (!match || !canMention(match[2])) return;
  return { raw: match[0], kind: match[1] as ChatMention["kind"], name: match[2] };
}

export function plainMentionParts(text: string): (string | ChatMention)[] {
  if (!text.includes("[bot:") && !text.includes("[topic:")) return [text];
  const parts: (string | ChatMention)[] = [];
  // Keep the original text, using Markdown's code boundaries only to skip literal examples.
  const { block, inline } = Lexer.rules;
  const tokens = /^ {0,3}(?:`{3,}|~{3,})|^(?: {4}| {0,3}\t)|`+|\\[[`]|\[(?:bot|topic):/gm;
  let start = 0;
  let token;
  while ((token = tokens.exec(text))) {
    const source = text.slice(token.index);
    if (!source.startsWith("[")) {
      const code =
        token.index === 0 || text[token.index - 1] === "\n"
          ? (block.normal.fences.exec(source) ??
            block.normal.code.exec(source) ??
            inline.normal.code.exec(source))
          : inline.normal.code.exec(source);
      if (code) tokens.lastIndex = token.index + code[0].length;
      continue;
    }
    const mention = readMention(source);
    if (!mention) continue;
    parts.push(text.slice(start, token.index), mention);
    start = token.index + mention.raw.length;
    tokens.lastIndex = start;
  }
  parts.push(text.slice(start));
  return parts;
}
