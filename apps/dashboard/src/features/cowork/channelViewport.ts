import { showCoworkError } from "./errorToast";
import { tick } from "svelte";
import type { createChannelFeed } from "./channelFeed.svelte";
import type { FeedChange } from "./teamSession.svelte";

export function channelViewport(
  state: ReturnType<typeof createChannelFeed>,
  element: () => HTMLElement | undefined,
  lastRead: () => number | undefined,
  signal: AbortSignal,
  visible: () => boolean,
  initialPosition?: "top" | "bottom",
) {
  let positioned = false;
  async function markVisible() {
    const feed = element();
    const watermark = lastRead();
    if (
      !feed ||
      watermark === undefined ||
      (state.loading && !state.messages.length) ||
      signal.aborted ||
      document.hidden ||
      !visible()
    )
      return;
    const bounds = feed.getBoundingClientRect();
    const row = Array.from(feed.querySelectorAll<HTMLElement>("article[data-seq]"))
      .reverse()
      .find((row) => {
        const rect = row.getBoundingClientRect();
        return rect.top < bounds.bottom && rect.bottom > bounds.top;
      });
    if (!row && state.messages.length) return;
    try {
      await state.markRead(Number(row?.dataset.seq ?? 0), watermark);
    } catch (error) {
      if (!signal.aborted) showCoworkError(error);
    }
  }
  async function refresh(change?: FeedChange, anchor?: string) {
    const feed = element();
    const follow =
      !feed ||
      !state.messages.length ||
      feed.scrollHeight - feed.scrollTop - feed.clientHeight < 64;
    await state.refresh(change, anchor);
    await position(follow, anchor);
  }
  async function position(follow: boolean, anchor?: string) {
    await tick();
    if (signal.aborted) return;
    const target = anchor && document.getElementById("message-" + anchor);
    const current = element();
    if (target) target.scrollIntoView({ block: "center" });
    else if (current && follow)
      current.scrollTop = !positioned && initialPosition === "top" ? 0 : current.scrollHeight;
    if (current) positioned = true;
    await markVisible();
  }
  async function older() {
    const feed = element();
    if (!feed || state.loadingOlder) return;
    const height = feed.scrollHeight;
    await state.older();
    await tick();
    if (!signal.aborted) feed.scrollTop += feed.scrollHeight - height;
  }
  return { refresh, older, markVisible, position };
}
