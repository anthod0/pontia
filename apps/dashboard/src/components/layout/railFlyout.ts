import { getContext, setContext } from "svelte";

const key = Symbol("sidebar flyout");
type Flyout = {
  close: () => void;
  deferHover?: (event: PointerEvent, show: () => void) => boolean;
};

export function provideRailFlyout() {
  let current: Flyout | undefined;
  const rail = {
    open(next: Flyout) {
      if (current !== next) current?.close();
      current = next;
    },
    release(owner: Flyout) {
      if (current === owner) current = undefined;
    },
    hover(event: PointerEvent, show: () => void) {
      if (event.pointerType !== "mouse") return;
      const anchor = event.currentTarget as HTMLElement;
      const showIfHovered = () => {
        if (anchor.matches(":hover")) show();
      };
      if (!current?.deferHover?.(event, showIfHovered)) show();
    },
  };
  return setContext(key, rail);
}

export function useRailFlyout() {
  return getContext<ReturnType<typeof provideRailFlyout>>(key);
}
