import type { InputHistory } from "./inputHistory";

function atLineEdge(input: HTMLTextAreaElement, up: boolean) {
  const { value, selectionStart: caret, selectionEnd } = input;
  if (caret !== selectionEnd) return false;
  const edge = up ? 0 : value.length;
  if (edge === caret) return true;
  if ((up ? value.slice(0, caret) : value.slice(caret)).includes("\n")) return false;

  // A textarea doesn't expose caret geometry. Measure the same wrapped text at its content width.
  const mirror = document.createElement("div");
  const style = getComputedStyle(input);
  Object.assign(mirror.style, {
    position: "fixed",
    visibility: "hidden",
    pointerEvents: "none",
    boxSizing: "content-box",
    width: `${input.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight)}px`,
    font: style.font,
    letterSpacing: style.letterSpacing,
    tabSize: style.tabSize,
    whiteSpace: style.whiteSpace,
    overflowWrap: style.overflowWrap,
    wordBreak: style.wordBreak,
    direction: style.direction,
  });
  const text = mirror.appendChild(document.createTextNode(value + "\u200b"));
  document.body.append(mirror);
  try {
    const range = document.createRange();
    const line = (offset: number) => {
      range.setStart(text, offset);
      range.collapse(true);
      return range.getBoundingClientRect().top;
    };
    return line(caret) === line(edge);
  } finally {
    mirror.remove();
  }
}

export function navigateReplyHistory(event: KeyboardEvent, history: InputHistory) {
  const input = event.currentTarget as HTMLTextAreaElement;
  if (input.readOnly) return;
  return history.navigate(event, input.value, (up) => atLineEdge(input, up));
}
