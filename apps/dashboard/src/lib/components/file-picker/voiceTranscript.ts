import { Extension, type Editor } from "@tiptap/core";
import { closeHistory, history, undo, redo } from "@tiptap/pm/history";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

export interface VoicePreview {
  committed: string;
  partial: string;
}

const transcript = new PluginKey<DecorationSet>("voiceTranscript");
export const voiceTranscript = Extension.create({
  name: "voiceTranscript",
  addProseMirrorPlugins() {
    return [
      history(),
      new Plugin({
        key: transcript,
        state: {
          init: () => DecorationSet.empty,
          apply(tr, previous) {
            const decorations = tr.getMeta(transcript);
            if (decorations) return DecorationSet.create(tr.doc, decorations);
            return tr.docChanged ? DecorationSet.empty : previous;
          },
        },
        props: { decorations: (state) => transcript.getState(state) },
      }),
    ];
  },
  addKeyboardShortcuts() {
    return {
      "Mod-z": () => undo(this.editor.state, this.editor.view.dispatch),
      "Mod-Shift-z": () => redo(this.editor.state, this.editor.view.dispatch),
      "Mod-y": () => redo(this.editor.state, this.editor.view.dispatch),
    };
  },
});

// Keep provisional words out of draft persistence, command matching and undo history.
export function previewTranscript(editor: Editor, preview?: VoicePreview, onlyWidget = false) {
  if (
    onlyWidget &&
    !transcript
      .getState(editor.state)
      ?.find()
      .some((d) => d.from === d.to)
  )
    return;
  const decorations: Decoration[] = [];
  if (preview && (preview.committed || preview.partial)) {
    const { committed, partial } = preview;
    const span = document.createElement("span");
    const tail = document.createElement("span");
    tail.className = "text-muted-foreground";
    tail.textContent = partial;
    span.append(committed, tail);
    decorations.push(Decoration.widget(1, span, { side: -1 }));
  }
  editor.view.dispatch(editor.state.tr.setMeta(transcript, decorations));
}

export function insertTranscript(editor: Editor, text: string) {
  if (!text) return;
  const tr = closeHistory(editor.state.tr).insertText(text);
  tr.setMeta(transcript, [Decoration.inline(1, 1 + text.length, { class: "bg-selected" })]);
  editor.view.dispatch(tr.scrollIntoView());
  editor.view.dispatch(closeHistory(editor.state.tr));
}
