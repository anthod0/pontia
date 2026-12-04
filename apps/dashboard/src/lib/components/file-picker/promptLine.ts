export const promptLineClass = "min-h-12 py-3 text-base";

export function observePromptWrap(wrapper: HTMLElement, onWrap: () => void) {
  const observer = new ResizeObserver(() => {
    const textbox = wrapper.querySelector<HTMLElement>('[role="textbox"]');
    if (!textbox) return;
    const style = getComputedStyle(textbox);
    const contentHeight =
      textbox.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    if (contentHeight > parseFloat(style.lineHeight) * 1.5) onWrap();
  });
  observer.observe(wrapper);
  return () => observer.disconnect();
}
