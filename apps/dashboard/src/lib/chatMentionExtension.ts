import { mount, unmount } from "svelte";
import { get } from "svelte/store";
import { t } from "./i18n";
import { Node } from "@tiptap/core";
import type { PluginKey } from "@tiptap/pm/state";
import Suggestion, { type SuggestionOptions, type SuggestionProps } from "@tiptap/suggestion";
import ChatMentionChip from "./components/ai-elements/message/chat-mention.svelte";
import { chatMentionContext, type ChatMention } from "./chatMention";

export type ChatMentionSuggestion = SuggestionProps<ChatMention>;

export function createChatMentionExtension(
  pluginKey: PluginKey,
  mentions: () => ChatMention[],
  render: SuggestionOptions<ChatMention>["render"],
) {
  return Node.create({
    name: "chatMention",
    inline: true,
    group: "inline",
    atom: true,
    addAttributes() {
      return { kind: {}, name: {} };
    },
    renderText({ node }) {
      return `[${node.attrs.kind}:${node.attrs.name}]`;
    },
    renderHTML({ node }) {
      return ["span", {}, `[${node.attrs.kind}:${node.attrs.name}]`];
    },
    addNodeView() {
      return ({ node }) => {
        const dom = document.createElement("span");
        dom.setAttribute("contenteditable", "false");
        const { kind, name } = node.attrs;
        dom.className = "inline-flex min-h-lh max-w-full items-center align-top";
        dom.title = get(t)(kind === "bot" ? "sourceHeader.bot" : "common.topic");
        const chip = mount(ChatMentionChip, {
          target: dom,
          props: { kind, name },
          context: new Map([[chatMentionContext, mentions]]),
        });
        return { dom, destroy: () => void unmount(chip) };
      };
    },
    priority: 210,
    addProseMirrorPlugins() {
      return [
        Suggestion<ChatMention>({
          editor: this.editor,
          pluginKey,
          char: "@",
          findSuggestionMatch: ({ $position: { pos, nodeBefore } }) => {
            const match = /(?:^|\s)(@([^\s@]*))$/u.exec(nodeBefore?.text ?? "");
            if (!match) return null;
            const [, text, query] = match;
            return { range: { from: pos - text.length, to: pos }, text, query };
          },
          command: ({ editor, range, props: { kind, name } }) => {
            const next = editor.state.doc.resolve(range.to).nodeAfter?.text;
            const content = [{ type: "chatMention", attrs: { kind, name } }];
            const space = { type: "text", text: " " };
            editor
              .chain()
              .focus()
              .insertContentAt(range, next && /^\s/.test(next) ? content : [...content, space])
              .run();
          },
          render,
        }),
      ];
    },
  });
}
