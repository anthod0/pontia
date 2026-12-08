import type { BotTopicSummary } from "../../api/types";

export function navigationTopics(
  open: BotTopicSummary[],
  limit: number,
  current?: BotTopicSummary | null,
) {
  const rows = open.slice(0, limit);
  if (current && !rows.some((topic) => topic.id === current.id)) {
    return [...rows.slice(0, limit - 1), current];
  }
  return rows;
}

export function focusAdjacentTopic(event: KeyboardEvent) {
  if (!["ArrowUp", "ArrowDown"].includes(event.key) || !(event.target instanceof HTMLAnchorElement))
    return;
  const links = [...(event.currentTarget as HTMLElement).querySelectorAll("a")];
  const next = links[links.indexOf(event.target) + (event.key === "ArrowDown" ? 1 : -1)];
  if (next) {
    event.preventDefault();
    next.focus();
  }
}
