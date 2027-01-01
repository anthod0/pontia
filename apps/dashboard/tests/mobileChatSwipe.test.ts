import { expect, onTestFinished, test, vi } from "vitest";
import { chatListSwipe, chatSwipe, closeChatList, swipeReply } from "../src/lib/mobile/gestures";

function setup(message = true, { layered = false, keyboard = false, list = false } = {}) {
  vi.stubGlobal("innerWidth", 400);
  const page = document.createElement("main");
  const target = document.createElement("div");
  target.textContent = "Message";
  page.append(target);
  document.body.append(page);
  const back = vi.fn();
  const reply = vi.fn();
  const move = vi.fn();
  const detach = message ? swipeReply(target, { reply, move }) : undefined;
  const layers = {
    list: document.createElement("div"),
    shade: document.createElement("div"),
  };
  const animation = { cancel: vi.fn(), onfinish: null as (() => void) | null };
  for (const layer of Object.values(layers)) {
    layer.animate = vi.fn(() => animation as unknown as Animation);
  }
  const destroy = list
    ? chatListSwipe(page, back)
    : chatSwipe(page, keyboard ? undefined : back, layered ? layers : undefined);
  onTestFinished(() => {
    destroy();
    detach?.();
    document.getSelection()?.removeAllRanges();
    page.remove();
    vi.unstubAllGlobals();
  });

  function touch(type: string, x: number, y = 0, time = 0) {
    const point = { clientX: x, clientY: y };
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.defineProperties(event, {
      touches: { value: type === "touchend" ? [] : [point] },
      changedTouches: { value: [point] },
      timeStamp: { value: time },
    });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  }
  function swipe(from: number, to: number, duration = 500) {
    touch("touchstart", from);
    const claimed = touch("touchmove", to);
    touch("touchend", to, 0, duration);
    return claimed;
  }
  return { page, target, touch, swipe, back, reply, move, layers, animation };
}

test("a page swipe ignores left and goes back to the right", () => {
  const { swipe, back } = setup(false);
  expect(swipe(200, 60)).toBe(false);
  expect(back).not.toHaveBeenCalled();
  swipe(200, 340);
  expect(back).toHaveBeenCalledOnce();
});

test("a message swipe vibrates at the threshold and replies only on release", () => {
  const { touch, reply, move, back } = setup();
  const vibrate = vi.fn();
  vi.stubGlobal("navigator", { vibrate });
  touch("touchstart", 200);
  expect(touch("touchmove", 192)).toBe(false);
  expect(touch("touchmove", 159)).toBe(true);
  expect(move).toHaveBeenCalledWith(41);
  expect(vibrate).not.toHaveBeenCalled();
  touch("touchmove", 158);
  expect(vibrate).toHaveBeenCalledOnce();
  touch("touchmove", 115);
  expect(vibrate).toHaveBeenCalledOnce();
  expect(reply).not.toHaveBeenCalled();
  touch("touchend", 158);
  expect(move).toHaveBeenLastCalledWith(0);
  expect(reply).toHaveBeenCalledOnce();
  expect(back).not.toHaveBeenCalled();
});

test("short, reversed and cancelled swipes spring back without replying", () => {
  const { touch, swipe, reply, move } = setup();
  swipe(200, 159, 20);
  expect(move).toHaveBeenLastCalledWith(0);
  for (const end of ["touchend", "touchcancel"]) {
    touch("touchstart", 200);
    touch("touchmove", 110);
    touch(end, end === "touchend" ? 160 : 110);
    expect(move).toHaveBeenLastCalledWith(0);
  }
  expect(reply).not.toHaveBeenCalled();
});

test("a long press leaves text selection alone", () => {
  const { touch, reply } = setup();
  touch("touchstart", 200);
  expect(touch("touchmove", 120, 0, 500)).toBe(false);
  touch("touchend", 120);
  expect(reply).not.toHaveBeenCalled();
});

test("short swipes require a fast flick and taps cannot trigger navigation", () => {
  const { swipe, back } = setup();
  swipe(200, 339);
  swipe(200, 220, 10);
  expect(back).not.toHaveBeenCalled();
  swipe(200, 260, 90);
  expect(back).toHaveBeenCalledOnce();
});

test("locks the horizontal direction after initial jitter and cancels a reversal", () => {
  const { touch, reply, back } = setup();
  touch("touchstart", 200);
  expect(touch("touchmove", 200, 8)).toBe(false);
  expect(touch("touchmove", 188, 8)).toBe(true);
  touch("touchend", 350);
  expect(back).not.toHaveBeenCalled();
  expect(reply).not.toHaveBeenCalled();
});

test("vertical and diagonal starts stay with the scroll view", () => {
  const { touch, back } = setup();
  touch("touchstart", 200);
  expect(touch("touchmove", 208, 6)).toBe(false);
  expect(touch("touchmove", 350, 6)).toBe(false);
  touch("touchend", 350);
  expect(back).not.toHaveBeenCalled();
});

test("leaves both 40px system gesture zones free", () => {
  const { swipe, reply, back } = setup();
  expect(swipe(39, 260)).toBe(false);
  expect(swipe(361, 120)).toBe(false);
  expect(back).not.toHaveBeenCalled();
  expect(reply).not.toHaveBeenCalled();
  swipe(40, 260);
  swipe(360, 120);
  expect(back).toHaveBeenCalledOnce();
  expect(reply).toHaveBeenCalledOnce();
});

test.each([
  ["pre", {}],
  ["table", {}],
  ["div", { "data-code-block": "" }],
  ["div", { class: "bot-chat-dock" }],
  ["div", { "data-shared-files": "" }],
] as const)("leaves touches inside %s %j alone", (tag, attributes) => {
  const { target, swipe, reply } = setup();
  const parent = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) parent.setAttribute(name, value);
  target.replaceWith(parent);
  parent.append(target);
  expect(swipe(200, 50)).toBe(false);
  expect(reply).not.toHaveBeenCalled();
});

test("does not claim a horizontal scroller even at its boundary", () => {
  const { target, swipe, back } = setup();
  target.style.overflowX = "auto";
  Object.defineProperty(target, "scrollWidth", { value: 500 });
  expect(swipe(200, 350)).toBe(false);
  expect(swipe(200, 80)).toBe(false);
  expect(back).not.toHaveBeenCalled();
});

test("a selection or dialog blocks navigation, including a dialog opened mid-swipe", () => {
  const { target, swipe, touch, back } = setup();
  document.getSelection()!.selectAllChildren(target);
  expect(swipe(200, 350)).toBe(false);
  expect(swipe(200, 80)).toBe(false);
  document.getSelection()!.removeAllRanges();
  touch("touchstart", 200);
  touch("touchmove", 350);
  target.role = "dialog";
  touch("touchend", 350);
  expect(swipe(200, 350)).toBe(false);
  expect(swipe(200, 80)).toBe(false);
  expect(back).not.toHaveBeenCalled();
});

test("The Bot list tracks the finger and completes the slide before navigating", () => {
  const { page, touch, back, layers, animation } = setup(true, { layered: true });
  touch("touchstart", 60);
  touch("touchmove", 260);
  expect(page.style.translate).toBe("");
  expect(layers.list.style.translate).toBe("-50%");
  expect(layers.shade.style.opacity).toBe("0.1");
  touch("touchend", 260, 0, 500);
  expect(layers.list.style.translate).toBe("-50%");
  expect(back).not.toHaveBeenCalled();
  expect(layers.list.animate).toHaveBeenCalledWith({ translate: "0%" }, expect.anything());
  animation.onfinish?.();
  expect(back).toHaveBeenCalledOnce();
});

test.each(["touchend", "touchcancel"])(
  "Bot chat springs back on a short or cancelled swipe (%s)",
  (end) => {
    const { touch, back, layers, animation } = setup(false, { layered: true });
    const x = end === "touchend" ? 150 : 300;
    touch("touchstart", 60);
    touch("touchmove", x);
    touch(end, x, 0, 500);
    expect(layers.list.animate).toHaveBeenCalledWith({ translate: "-100%" }, expect.anything());
    animation.onfinish?.();
    expect(back).not.toHaveBeenCalled();
    expect(layers.list.style.translate).toBe("");
    expect(layers.shade.style.opacity).toBe("");
  },
);

test("a fast Bot flick waits for completion while a left swipe only replies", () => {
  const { swipe, reply, back, layers, animation } = setup(true, { layered: true });
  swipe(200, 140);
  expect(reply).toHaveBeenCalledOnce();
  expect(layers.list.animate).not.toHaveBeenCalled();
  swipe(200, 260, 90);
  expect(back).not.toHaveBeenCalled();
  animation.onfinish?.();
  expect(back).toHaveBeenCalledOnce();
});

test("the keyboard blocks Bot navigation but leaves message replies available", () => {
  const { swipe, layers, back, reply } = setup(true, { layered: true, keyboard: true });
  expect(swipe(60, 260)).toBe(false);
  expect(layers.list.animate).not.toHaveBeenCalled();
  expect(back).not.toHaveBeenCalled();
  swipe(200, 140);
  expect(reply).toHaveBeenCalledOnce();
});

test("history navigation cancels a pending Bot return", () => {
  const { swipe, layers, animation, back } = setup(false, { layered: true });
  swipe(60, 260);
  window.dispatchEvent(new PopStateEvent("popstate"));
  expect(animation.cancel).toHaveBeenCalled();
  expect(animation.onfinish).toBeNull();
  expect(layers.list.style.translate).toBe("");
  expect(back).not.toHaveBeenCalled();
});

test("returning to chat slides the list away and undims the chat", () => {
  const { layers } = setup();
  closeChatList(layers);
  expect(layers.list.animate).toHaveBeenCalledWith(
    { translate: ["0%", "-100%"] },
    expect.anything(),
  );
  expect(layers.shade.animate).toHaveBeenCalledWith({ opacity: [0.2, 0] }, expect.anything());
});

test("the list accepts only left swipes and suppresses the following row click", () => {
  const { target, swipe, back } = setup(false, { list: true });
  const click = vi.fn();
  target.addEventListener("click", click);
  expect(swipe(80, 300)).toBe(false);
  expect(swipe(361, 100)).toBe(false);
  expect(swipe(300, 161)).toBe(true);
  target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
  expect(click).not.toHaveBeenCalled();
  target.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
  expect(click).toHaveBeenCalledOnce();
  swipe(300, 253, 40);
  expect(back).not.toHaveBeenCalled();
  swipe(300, 252, 80);
  swipe(300, 160);
  expect(back).toHaveBeenCalledTimes(2);
});

test.each(["dialog", "alertdialog", "menu", "listbox", "popover"])(
  "a %s blocks the list swipe even if opened before release",
  (role) => {
    const { target, touch, swipe, back } = setup(false, { list: true });
    touch("touchstart", 300);
    touch("touchmove", 100);
    if (role === "popover") target.dataset.popoverContent = "";
    else target.role = role;
    touch("touchend", 100);
    expect(swipe(300, 100)).toBe(false);
    expect(back).not.toHaveBeenCalled();
  },
);

test("session rows keep their own pin and archive gestures when the list can reopen chat", () => {
  const { target, swipe, back } = setup(false, { list: true });
  target.dataset.sessionSwipe = "";
  expect(swipe(300, 100)).toBe(false);
  expect(swipe(100, 300)).toBe(false);
  expect(back).not.toHaveBeenCalled();
});
