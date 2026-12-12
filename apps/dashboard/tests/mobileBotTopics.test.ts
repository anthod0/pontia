import { expect, test } from "vitest";
import { topicStatus, unpinnedStatus } from "../src/views/mobile/bots/topicStatus";

const todo = { pinned: false, work_status: { kind: "idle" }, open_todo_count: 1 } as const;
const running = { ...todo, work_status: { kind: "processing" } } as const;

test("running takes priority over todos on a topic and across unpinned topics", () => {
  expect(topicStatus(running)).toBe("running");
  expect(topicStatus(todo)).toBe("todo");
  expect(unpinnedStatus([todo, running])).toBe("running");
  expect(unpinnedStatus([running, todo])).toBe("running");
});

test("the topic entry excludes pinned activity and idle topics without todos", () => {
  const pinned = { ...running, pinned: true };
  expect(unpinnedStatus([pinned, todo])).toBe("todo");
  expect(unpinnedStatus([pinned, { ...todo, pinned: true }])).toBeUndefined();
  expect(unpinnedStatus([{ ...todo, open_todo_count: 0 }])).toBeUndefined();
  expect(unpinnedStatus([])).toBeUndefined();
});
