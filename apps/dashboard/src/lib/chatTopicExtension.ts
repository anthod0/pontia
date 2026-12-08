import { Extension } from "@tiptap/core";
import type { PluginKey } from "@tiptap/pm/state";
import Suggestion, { type SuggestionOptions, type SuggestionProps } from "@tiptap/suggestion";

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
