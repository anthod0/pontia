import { Extension, type Editor } from "@tiptap/core";
import { closeHistory, history, undo, redo } from "@tiptap/pm/history";
import { Plugin, PluginKey, TextSelection, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

export interface VoicePreview {
  at: number;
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

function prefix(state: EditorState, at: number, text: string) {
  const before = state.doc.textBetween(at - 1, at, "", "\n");
  return before &&
    text &&
    !/[\s\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u.test(
      before + text[0],
    )
    ? " "
    : "";
}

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
    const { at, committed, partial } = preview;
    const span = document.createElement("span");
    const tail = document.createElement("span");
    tail.className = "text-muted-foreground";
    tail.textContent = partial;
    span.append(prefix(editor.state, at, committed + partial) + committed, tail);
    decorations.push(Decoration.widget(at, span, { side: -1 }));
  }
  editor.view.dispatch(editor.state.tr.setMeta(transcript, decorations));
}

export function transcriptTransaction(state: EditorState, at: number, text: string) {
  const value = prefix(state, at, text) + text;
  const tr = closeHistory(state.tr).insertText(value, at, at);
  const end = at + value.length;
  tr.setSelection(TextSelection.create(tr.doc, end));
  tr.setMeta(transcript, [Decoration.inline(at, end, { class: "bg-selected" })]);
  return tr;
}

export function insertTranscript(editor: Editor, at: number, text: string) {
  if (!text) return;
  editor.view.dispatch(transcriptTransaction(editor.state, at, text).scrollIntoView());
  editor.view.dispatch(closeHistory(editor.state.tr));
}
