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
