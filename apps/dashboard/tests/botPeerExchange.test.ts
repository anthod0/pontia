import { expect, test } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/svelte";
import type { BotPeerMessage } from "../src/api/types";
import BotPeerExchange from "../src/components/bots/BotPeerExchange.svelte";
import { groupPeerExchanges } from "../src/components/bots/peerExchanges";

function message(n: number, from: string, to: string, content = ""): BotPeerMessage {
  return {
    kind: "peer_message",
    id: String(n),
    thread_id: String(n),
    reply_to_id: null,
    from_bot_id: from,
    to_bot_id: to,
    from_topic_id: null,
    to_topic_id: null,
    content,
    delivery_status: "accepted",
    hop: 0,
    created_at: new Date(n * 60000).toISOString(),
  };
}

test("groups both directions across threads until another peer or timeline entry intervenes", () => {
  const notice = {
    kind: "turn.failed" as const,
    id: "notice",
    session_id: "s",
    turn_id: null,
    failure: { category: "network" as const, summary: "Connection lost", retryable: true },
    created_at: new Date().toISOString(),
  };
  const entries = [
    message(1, "orbit", "atlas"),
    message(2, "atlas", "orbit"),
    message(3, "scout", "orbit"),
    message(4, "orbit", "atlas"),
    notice,
    message(5, "atlas", "orbit"),
  ];
  expect(
    groupPeerExchanges(entries, "orbit", new Set()).map((row) =>
      row.kind === "peer_exchange" ? [row.peerId, ...row.messages.map((m) => m.id)] : row.id,
    ),
  ).toEqual([["atlas", "1", "2"], ["scout", "3"], ["atlas", "4"], "notice", ["atlas", "5"]]);
});

test("keeps an exchange mounted as older history and new messages extend it", () => {
  const messages = [
    message(1, "orbit", "atlas"),
    message(2, "atlas", "orbit"),
    message(3, "orbit", "atlas"),
  ];
  const [existing] = groupPeerExchanges([messages[1]], "orbit", new Set());
  expect(groupPeerExchanges(messages, "orbit", new Set([existing.id]))).toMatchObject([
    { id: existing.id, messages },
  ]);
});

test("opens and closes a transcript with the sender and formatted body of each message", async () => {
  const messages = [
    {
      ...message(1, "orbit", "atlas", "Check `index.sql`"),
      delivery_status: "failed" as const,
      failure: { category: "network" as const, summary: "Peer offline", retryable: true },
    },
    message(2, "atlas", "orbit", "Ready to ship."),
  ];
  const { container } = render(BotPeerExchange, {
    exchange: { kind: "peer_exchange", id: "1", peerId: "atlas", messages },
    bot: { name: "Orbit", avatar_shape: "classic", avatar_color: "blue" },
    peer: { name: "Atlas", avatar_shape: "mochi", avatar_color: "aqua" },
  });
  const toggle = screen.getByRole("button", { name: /2 messages with.*Atlas/i, expanded: false });
  expect(screen.queryByRole("article")).toBeNull();
  await fireEvent.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  const [sent, received] = screen.getAllByRole("article");
  expect(within(sent).getByText("Peer offline")).toBeVisible();
  expect(within(sent).getByText("Orbit")).toBeVisible();
  expect(within(sent).getByText("index.sql", { selector: "code" })).toBeVisible();
  expect(within(received).getByText("Atlas")).toBeVisible();
  expect(container.querySelector("time")).toBeNull();
  expect(within(received).getByText("Ready to ship.")).toBeVisible();
  await fireEvent.click(toggle);
  expect(screen.queryByRole("article")).toBeNull();
});

test("keeps each topic exchange separate in the main conversation", () => {
  const peer = message(1, "orbit", "orbit");
  const entries = [
    { ...peer, to_topic_id: "design" },
    { ...peer, id: "2", from_topic_id: "design" },
    { ...peer, id: "3", from_topic_id: "review" },
  ];
  expect(groupPeerExchanges(entries, "orbit", new Set())).toMatchObject([
    { peerId: "design", messages: entries.slice(0, 2) },
    { peerId: "review", messages: entries.slice(2) },
  ]);
});
