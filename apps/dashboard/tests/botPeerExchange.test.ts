import { expect, test } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/svelte";
import type { BotPeerMessage } from "../src/api/types";
import BotPeerExchange from "../src/components/bots/BotPeerExchange.svelte";
import { groupBotFeedRows } from "../src/components/bots/botFeedRows";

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
    groupBotFeedRows(entries, new Set()).map((row) =>
      row.kind === "peer_exchange" ? row.messages.map((m) => m.id) : row.id,
    ),
  ).toEqual([["1", "2"], ["3"], ["4"], "notice", ["5"]]);
});

test("keeps an exchange mounted as older history and new messages extend it", () => {
  const messages = [
    message(1, "orbit", "atlas"),
    message(2, "atlas", "orbit"),
    message(3, "orbit", "atlas"),
  ];
  const [existing] = groupBotFeedRows([messages[1]], new Set());
  expect(groupBotFeedRows(messages, new Set([existing.id]))).toMatchObject([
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
    exchange: { kind: "peer_exchange", id: "1", messages },
    botId: "orbit",
    bots: [
      { bot_id: "orbit", name: "Orbit", avatar_shape: "classic", avatar_color: "blue" },
      { bot_id: "atlas", name: "Atlas", avatar_shape: "mochi", avatar_color: "aqua" },
    ],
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

test("collapses an open transcript from its end and returns focus to the header toggle", async () => {
  render(BotPeerExchange, {
    exchange: {
      kind: "peer_exchange",
      id: "1",

      messages: [message(1, "orbit", "atlas", "A long report")],
    },
    botId: "orbit",
    bots: [
      { bot_id: "orbit", name: "Orbit", avatar_shape: "classic", avatar_color: "blue" },
      { bot_id: "atlas", name: "Atlas", avatar_shape: "mochi", avatar_color: "aqua" },
    ],
  });
  const toggle = screen.getByRole("button", { expanded: false });
  await fireEvent.click(toggle);
  const article = screen.getByRole("article");
  const hide = screen.getByRole("button", { name: "Hide" });
  expect(article.compareDocumentPosition(hide) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await fireEvent.click(hide);
  expect(screen.queryByRole("article")).toBeNull();
  expect(screen.queryByRole("button", { name: "Hide" })).toBeNull();
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(toggle).toHaveFocus();
});

test("keeps each topic exchange separate in the main conversation", () => {
  const peer = message(1, "orbit", "orbit");
  const entries = [
    { ...peer, to_topic_id: "design" },
    { ...peer, id: "2", from_topic_id: "design" },
    { ...peer, id: "3", from_topic_id: "review" },
  ];
  expect(groupBotFeedRows(entries, new Set())).toMatchObject([
    { messages: entries.slice(0, 2) },
    { messages: entries.slice(2) },
  ]);
});

test("labels a topic exchange in the main conversation with the Bot and its topic", () => {
  const peer = {
    ...message(1, "orbit", "orbit"),
    from_topic_id: "design",
    from_topic_title: "Design",
  };
  render(BotPeerExchange, {
    exchange: { kind: "peer_exchange", id: "1", messages: [peer] },
    botId: "orbit",
    bots: [
      { bot_id: "orbit", name: "Orbit", avatar_shape: "classic", avatar_color: "blue" },
      { bot_id: "atlas", name: "Atlas", avatar_shape: "mochi", avatar_color: "aqua" },
    ],
  });
  const toggle = screen.getByRole("button", { expanded: false });
  expect(toggle).toHaveTextContent(/From\s*Orbit\s*#Design\s*· 1/);
  expect(within(toggle).getByText("Orbit").previousElementSibling?.tagName).toBe("svg");
  expect(within(toggle).getByText("#Design")).toBeVisible();
});

test("groups reversed topic pairs and hides the exchange in the owning main feed", () => {
  const request = {
    ...message(1, "orbit", "atlas"),
    from_topic_id: "design",
    to_topic_id: "review",
  };
  const reply = { ...message(2, "atlas", "orbit"), from_topic_id: "review", to_topic_id: "design" };
  const third = { ...request, id: "3", to_topic_id: "deploy" };
  const groups = groupBotFeedRows([request, reply, third], new Set());
  expect(groups).toMatchObject([{ messages: [request, reply] }, { messages: [third] }]);
  const exchange = groups[0];
  if (exchange.kind !== "peer_exchange") throw new Error("Expected a peer exchange");
  render(BotPeerExchange, { exchange, botId: "orbit" });
  expect(screen.queryByRole("button")).toBeNull();
});

test("shows a Topic and peer Bot round trip only to its two participants", async () => {
  const request = { ...message(1, "orbit", "atlas"), from_topic_id: "blog" };
  const reply = { ...message(2, "atlas", "orbit"), to_topic_id: "blog" };
  const exchange = { kind: "peer_exchange" as const, id: request.id, messages: [request, reply] };
  const view = render(BotPeerExchange, { exchange, botId: "orbit" });
  expect(screen.queryByRole("button")).toBeNull();
  await view.rerender({ exchange, botId: "orbit", topicId: "blog" });
  expect(screen.getByRole("button")).toHaveTextContent("atlas");
  await view.rerender({ exchange, botId: "atlas", topicId: null });
  expect(screen.getByRole("button")).toHaveTextContent("#blog");
});
