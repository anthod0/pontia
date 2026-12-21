import { expect, test } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import type { BotTriggerEvent } from "../src/api/types";
import EventBar from "../src/components/bots/BotTriggerEvent.svelte";
import { groupBotFeedRows } from "../src/components/bots/botFeedRows";

const event: BotTriggerEvent = {
  kind: "trigger_event",
  id: "e",
  trigger_id: "t",
  trigger_name: "Releases",
  source_kind: "rss",
  created_at: "2026-12-21T00:00:00Z",
  event_kind: "test",
  summary: "New release",
  note: "Check changelog",
  payload: { entries: ["Version 2"] },
  delivery_status: "permanent_failure",
  delivery_error: "Rejected",
};

test("keeps group identity across pages and shows a failed event inside a mixed group", async () => {
  const events = [
    event,
    {
      ...event,
      id: "f",
      trigger_id: null,
      trigger_name: "Updates",
      event_kind: "recovered" as const,
      delivery_status: "delivered" as const,
      delivery_error: null,
    },
  ];
  expect(groupBotFeedRows(events, new Set(["f"]))).toEqual([
    { kind: "trigger_group", id: "f", events },
  ]);
  render(EventBar, { props: { events } });
  expect(screen.getByText("Delivery failed")).toBeInTheDocument();
  expect(screen.queryByText(/Version 2/)).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: /Received 2 trigger events/ }));
  expect(screen.getAllByText(/Version 2/)).toHaveLength(2);
  expect(screen.getByText(/Rejected/)).toBeInTheDocument();
  expect(screen.getByRole("link")).toHaveAttribute("href", "/dashboard/triggers?id=t");
  await fireEvent.click(screen.getByRole("button", { expanded: true }));
  expect(screen.queryByRole("link")).toBeNull();
});

test("counts repeat events from one trigger", () => {
  render(EventBar, { props: { events: [event, { ...event, id: "f" }] } });
  expect(screen.getByText("Triggered 2 times")).toBeInTheDocument();
});
