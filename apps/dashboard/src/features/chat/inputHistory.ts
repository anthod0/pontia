import { readStoredWith, scopedKey, writeStored } from "$lib/storage/webStorage";

type Entry = { text: string; draft?: string };

export function createInputHistory(deviceId: string, draftId: string) {
  const key = scopedKey("pontia.inputHistory", deviceId);
  let entries: string[] = [];
  let index = -1;
  let original = "";

  function read(): Entry[] {
    return (
      readStoredWith(key, (saved) => {
        const list: unknown = JSON.parse(saved);
        if (!Array.isArray(list)) return;
        return list.filter(
          (entry): entry is Entry =>
            typeof entry?.text === "string" &&
            (entry.draft === undefined || typeof entry.draft === "string"),
        );
      }) ?? []
    );
  }

  function save(text: string, sent: boolean, editing?: string) {
    const stored = read();
    const history = stored.filter((entry) => entry.draft !== draftId);
    if (text.trim() && (history[0]?.text !== text || history[0].draft !== undefined)) {
      history.unshift(sent ? { text } : { text, draft: draftId });
    }
    // Sending may finish after the user has already blurred the next message.
    const newerDraft =
      editing &&
      editing !== text &&
      stored.find((entry) => entry.draft === draftId && entry.text === editing);
    if (newerDraft) history.unshift(newerDraft);
    writeStored(key, JSON.stringify(history.slice(0, 30)));
  }

  return {
    blur(text: string) {
      if (text.trim()) save(text, false);
    },
    sent(text: string, editing?: string) {
      save(text, true, editing);
      index = -1;
    },
    navigate(event: KeyboardEvent, value: string, atEdge: (up: boolean) => boolean) {
      const up = event.key === "ArrowUp";
      if (
        (!up && event.key !== "ArrowDown") ||
        event.defaultPrevented ||
        event.isComposing ||
        event.keyCode === 229 ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.shiftKey
      )
        return;
      if (index >= 0 && entries[index] !== value) index = -1;
      if ((!up && index < 0) || !atEdge(up)) return;
      if (index < 0) {
        const texts = read().map((entry) => entry.text);
        entries = texts.filter((text, i) => text !== (i ? texts[i - 1] : value));
        original = value;
      }
      if (up && index + 1 >= entries.length) return;
      index += up ? 1 : -1;
      event.preventDefault();
      return index < 0 ? original : entries[index];
    },
  };
}
export type InputHistory = ReturnType<typeof createInputHistory>;
