import { Extension } from "@tiptap/core";
import type { PluginKey } from "@tiptap/pm/state";
import Suggestion, { type SuggestionOptions, type SuggestionProps } from "@tiptap/suggestion";
import type { ChatMention } from "./chatMention";

export type ChatMentionSuggestion = SuggestionProps<ChatMention>;

export function createChatMentionExtension(
  pluginKey: PluginKey,
  render: SuggestionOptions<ChatMention>["render"],
) {
  return Extension.create({
    name: "chatMentionSuggestion",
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
            const space = next && /^\s/.test(next) ? "" : " ";
            editor
              .chain()
              .focus()
              .insertContentAt(range, { type: "text", text: `[${kind}:${name}]${space}` })
              .run();
          },
          render,
        }),
      ];
    },
  });
}
