import { tapFeedback } from "./haptic";

export const backEdge = 24;

export function edgeSwipeBack(node: HTMLElement, back?: () => void) {
  let start: PointerEvent | null = null;
  function reset() {
    if (!start) return;
    start = null;
    node.style.removeProperty("translate");
  }
  function down(event: PointerEvent) {
    if (back && event.pointerType === "touch" && event.isPrimary && event.clientX <= backEdge)
      start = event;
  }
  function move(event: PointerEvent) {
    if (!start || start.pointerId !== event.pointerId) return;
    const dx = event.clientX - start.clientX;
    if (Math.abs(event.clientY - start.clientY) > Math.max(dx, 12)) reset();
    else if (dx > 10) node.style.translate = Math.min(node.offsetWidth, dx) + "px 0";
  }
  function up(event: PointerEvent) {
    const completed =
      start && start.pointerId === event.pointerId && event.clientX - start.clientX >= 72;
    reset();
    if (completed) back?.();
  }
  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", up);
  node.addEventListener("pointercancel", reset);
  window.addEventListener("popstate", reset);
  return {
    update(next?: () => void) {
      reset();
      back = next;
    },
    destroy() {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", reset);
      window.removeEventListener("popstate", reset);
    },
  };
}

function reservedTarget(target: Element, node: HTMLElement) {
  if (
    target.closest(
      "[data-session-swipe], pre, table, [data-code-block], [data-shared-file], [data-shared-files], [data-user-message-uploads], .bot-chat-dock, input, textarea, [contenteditable=true]",
    )
  )
    return true;
  for (let el: Element | null = target; el && el !== node; el = el.parentElement) {
    if (
      el.scrollWidth > el.clientWidth &&
      ["auto", "scroll"].includes(getComputedStyle(el).overflowX)
    )
      return true;
  }
  return false;
}

function blocked() {
  return (
    document.getSelection()?.isCollapsed === false ||
    document.querySelector(
      '[role="dialog"], [role="alertdialog"], [role="menu"], [data-popover-content], [role="listbox"]',
    )
  );
}

export const replyThreshold = 42;
type SwipeReply = { move: (distance: number) => void; reply: () => void };
const replies = new WeakMap<Element, SwipeReply>();

export function swipeReply(node: HTMLElement, actions: SwipeReply) {
  node.dataset.swipeReply = "";
  replies.set(node, actions);
  return () => {
    delete node.dataset.swipeReply;
    replies.delete(node);
  };
}

type BackLayers = { list: HTMLElement; shade: HTMLElement };

const dimOpacity = 0.2;

function slideOptions() {
  return {
    duration: matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 220,
    easing: "cubic-bezier(0.2, 0, 0, 1)",
  };
}

export function closeChatList({ list, shade }: BackLayers) {
  const options = slideOptions();
  list.animate({ translate: ["0%", "-100%"] }, options);
  shade.animate({ opacity: [dimOpacity, 0] }, options);
}

function chatBackTransition({ list, shade }: BackLayers) {
  let animations: Animation[] = [];

  function reset() {
    for (const animation of animations) {
      animation.onfinish = null;
      animation.cancel();
    }
    animations = [];
    list.style.removeProperty("translate");
    shade.style.removeProperty("opacity");
  }

  return {
    get settling() {
      return animations.length > 0;
    },
    move(distance: number) {
      const progress = Math.min(1, Math.max(0, distance / window.innerWidth));
      list.style.translate = (progress - 1) * 100 + "%";
      shade.style.opacity = String(progress * dimOpacity);
    },
    settle(commit?: () => void) {
      const options = { ...slideOptions(), fill: "forwards" } as const;
      animations = [
        list.animate({ translate: commit ? "0%" : "-100%" }, options),
        shade.animate({ opacity: commit ? dimOpacity : 0 }, options),
      ];
      animations[0].onfinish = () => {
        if (commit && !blocked()) commit();
        else reset();
      };
    },
    reset,
  };
}

export function chatSwipe(node: HTMLElement, back?: () => void, layers?: BackLayers) {
  return pageSwipe(node, "chat", back, layers);
}

export function chatListSwipe(node: HTMLElement, openChat: () => void) {
  return pageSwipe(node, "list", openChat);
}

function pageSwipe(
  node: HTMLElement,
  page: "chat" | "list",
  navigate?: () => void,
  layers?: BackLayers,
) {
  const navigationDirection = page === "list" ? -1 : 1;
  const transition = layers && chatBackTransition(layers);
  let row: Element | null = null;
  let reply: SwipeReply | undefined;
  let ready = false;
  let start: Touch | undefined;
  let startedAt = 0;
  let direction = 0;
  let suppressClick = false;

  function allowClick() {
    suppressClick = false;
  }

  function click(event: MouseEvent) {
    if (!suppressClick || !event.detail) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }

  function clearGesture() {
    start = undefined;
    if (direction < 0) reply?.move(0);
    row = null;
    reply = undefined;
    ready = false;
    direction = 0;
    node.style.removeProperty("translate");
  }

  function reset() {
    clearGesture();
    transition?.reset();
  }

  function cancel() {
    if (direction > 0) transition?.settle();
    clearGesture();
  }

  function down(event: TouchEvent) {
    if (transition?.settling) return;
    cancel();
    if (event.touches.length !== 1 || event.defaultPrevented) return;
    const touch = event.touches[0];
    if (touch.clientX < 40 || touch.clientX > window.innerWidth - 40 || blocked()) return;
    if (!(event.target instanceof Element) || reservedTarget(event.target, node)) return;
    row = page === "chat" ? event.target.closest("[data-swipe-reply]") : null;
    reply = row ? replies.get(row) : undefined;
    start = touch;
    startedAt = event.timeStamp;
  }

  function move(event: TouchEvent) {
    if (!start) return;
    const touch = event.touches[0];
    if (event.touches.length !== 1 || !event.cancelable || blocked()) return cancel();
    const dx = touch.clientX - start.clientX;
    if (!direction) {
      const dy = touch.clientY - start.clientY;
      if (Math.hypot(dx, dy) <= 8) return;
      if (Math.abs(dx) < 1.5 * Math.abs(dy)) return cancel();
      if (Math.sign(dx) === navigationDirection) {
        if (!navigate) return cancel();
      } else if (!reply || event.timeStamp - startedAt >= 450) return cancel();
      direction = Math.sign(dx);
    }
    event.preventDefault();
    if (page === "list") {
      suppressClick = true;
    } else if (direction < 0) {
      const distance = Math.max(0, -dx);
      if (!ready && distance >= replyThreshold) tapFeedback();
      ready = distance >= replyThreshold;
      reply?.move(distance);
    } else if (transition) {
      transition.move(dx);
    } else {
      node.style.translate = Math.max(0, dx) * 0.35 + "px 0";
    }
  }

  function up(event: TouchEvent) {
    if (!start) return;
    const distance = direction * (event.changedTouches[0].clientX - start.clientX);

    let action;
    if (direction === navigationDirection) {
      const flick = distance >= 48 && distance >= (event.timeStamp - startedAt) * 0.6;
      if (distance >= window.innerWidth * 0.35 || flick) action = navigate;
    } else if (distance >= replyThreshold && row && replies.get(row) === reply) {
      action = reply?.reply;
    }
    const allowed = !event.touches.length && !blocked();
    const sliding = direction > 0 && transition;
    clearGesture();
    if (sliding) sliding.settle(allowed ? action : undefined);
    else if (allowed) action?.();
  }

  if (page === "list") {
    node.addEventListener("pointerdown", allowClick);
    node.addEventListener("touchstart", allowClick);
    node.addEventListener("click", click, true);
  }
  node.addEventListener("touchstart", down, { passive: true });
  node.addEventListener("touchmove", move, { passive: false });
  node.addEventListener("touchend", up);
  node.addEventListener("touchcancel", cancel);
  window.addEventListener("popstate", reset);
  return () => {
    reset();
    node.removeEventListener("pointerdown", allowClick);
    node.removeEventListener("touchstart", allowClick);
    node.removeEventListener("click", click, true);
    node.removeEventListener("touchstart", down);
    node.removeEventListener("touchmove", move);
    node.removeEventListener("touchend", up);
    node.removeEventListener("touchcancel", cancel);
    window.removeEventListener("popstate", reset);
  };
}
