import { Extension } from "@tiptap/core";
import type { PluginKey } from "@tiptap/pm/state";
import Suggestion, {
  findSuggestionMatch,
  type SuggestionOptions,
  type SuggestionProps,
} from "@tiptap/suggestion";

export type ChatTopicSuggestion = SuggestionProps<string, string>;

export function createChatTopicExtension(options: {
  pluginKey: PluginKey;
  onSelect: (id: string) => void;
  render: SuggestionOptions<string, string>["render"];
}) {
  return Extension.create({
    name: "chatTopicSuggestion",
    priority: 200,
    addProseMirrorPlugins() {
      return [
        Suggestion<string, string>({
          editor: this.editor,
          pluginKey: options.pluginKey,
          char: "#",
          allowedPrefixes: [" ", "\t"],
          findSuggestionMatch: (config) => {
            const { pos, doc, nodeBefore } = config.$position;
            const text = nodeBefore?.text;
            if (text?.startsWith("#") && pos === doc.content.size - 1 && pos === text.length + 1) {
              return { range: { from: 1, to: pos }, query: text.slice(1), text };
            }
            return findSuggestionMatch(config);
          },
          command: ({ editor, range, props: id }) => {
            editor.commands.deleteRange(range);
            options.onSelect(id);
          },
          render: options.render,
        }),
      ];
    },
  });
}
