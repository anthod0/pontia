import type { BotTopicSummary } from "../../../api/types";

type Topic = Pick<BotTopicSummary, "work_status" | "open_todo_count" | "pinned">;

export function topicStatus(topic: Topic) {
  if (topic.work_status.kind !== "idle") return "running";
  if (topic.open_todo_count) return "todo";
}

export function unpinnedStatus(topics: Topic[]) {
  let todo = false;
  for (const topic of topics) {
    if (topic.pinned) continue;
    const status = topicStatus(topic);
    if (status === "running") return status;
    if (status === "todo") todo = true;
  }
  return todo ? "todo" : undefined;
}
