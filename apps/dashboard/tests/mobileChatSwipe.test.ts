import { expect, onTestFinished, test, vi } from "vitest";
import { chatSwipe } from "../src/lib/mobile/gestures";

function setup() {
  vi.stubGlobal("innerWidth", 400);
  const page = document.createElement("main");
  const target = document.createElement("div");
  target.textContent = "Message";
  page.append(target);
  document.body.append(page);
  const back = vi.fn();
  const more = vi.fn();
  const destroy = chatSwipe(page, back, more);
  onTestFinished(() => {
    destroy();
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
  return { target, touch, swipe, back, more };
}

test("a central swipe opens More to the left and goes back to the right", () => {
  const { swipe, back, more } = setup();
  swipe(200, 60);
  expect(more).toHaveBeenCalledOnce();
  expect(back).not.toHaveBeenCalled();
  swipe(200, 340);
  expect(back).toHaveBeenCalledOnce();
  expect(more).toHaveBeenCalledOnce();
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
  const { touch, more, back } = setup();
  touch("touchstart", 200);
  expect(touch("touchmove", 200, 9)).toBe(false);
  expect(touch("touchmove", 188, 8)).toBe(true);
  touch("touchend", 350);
  expect(back).not.toHaveBeenCalled();
  expect(more).not.toHaveBeenCalled();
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
  const { swipe, more, back } = setup();
  expect(swipe(39, 260)).toBe(false);
  expect(swipe(361, 120)).toBe(false);
  expect(back).not.toHaveBeenCalled();
  expect(more).not.toHaveBeenCalled();
  swipe(40, 260);
  swipe(360, 120);
  expect(back).toHaveBeenCalledOnce();
  expect(more).toHaveBeenCalledOnce();
});

test.each([
  ["pre", {}],
  ["table", {}],
  ["div", { "data-code-block": "" }],
  ["div", { class: "bot-chat-dock" }],
  ["div", { "data-shared-files": "" }],
] as const)("leaves touches inside %s %j alone", (tag, attributes) => {
  const { target, swipe, more } = setup();
  const parent = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) parent.setAttribute(name, value);
  target.replaceWith(parent);
  parent.append(target);
  expect(swipe(200, 50)).toBe(false);
  expect(more).not.toHaveBeenCalled();
});

test("does not claim a horizontal scroller even at its boundary", () => {
  const { target, swipe, back } = setup();
  target.style.overflowX = "auto";
  Object.defineProperty(target, "scrollWidth", { value: 500 });
  expect(swipe(200, 350)).toBe(false);
  expect(back).not.toHaveBeenCalled();
});

test("a selection or dialog blocks navigation, including a dialog opened mid-swipe", () => {
  const { target, swipe, touch, back } = setup();
  document.getSelection()!.selectAllChildren(target);
  expect(swipe(200, 350)).toBe(false);
  document.getSelection()!.removeAllRanges();
  touch("touchstart", 200);
  touch("touchmove", 350);
  target.role = "dialog";
  touch("touchend", 350);
  expect(swipe(200, 350)).toBe(false);
  expect(back).not.toHaveBeenCalled();
});
