import { CoworkApi } from "../../src/features/cowork/api";
import { expect, test, vi } from "vitest";
import { teamPresence } from "../../src/features/cowork/presence.svelte";
import type { TeamSnapshot } from "../../src/features/cowork/types";

test("a snapshot in flight preserves presence updates received while loading", () => {
  const current: Partial<TeamSnapshot> = {};
  const update = (fields: Partial<TeamSnapshot>) => Object.assign(current, fields);
  const presence = teamPresence(new CoworkApi(vi.fn()), update, new AbortController().signal);
  const snapshot = {
    online_user_ids: ["me"],
    my_presence_preference: "online",
  } as TeamSnapshot;
  presence.beginLoad();
  presence.receive({ type: "self.presence_updated", preference: "invisible" });
  presence.receive({ type: "presence.updated", online_user_ids: ["peer"] });
  expect(current).toEqual({ my_presence_preference: "invisible", online_user_ids: ["peer"] });
  expect(presence.finishLoad(snapshot)).toEqual({
    my_presence_preference: "invisible",
    online_user_ids: ["peer"],
  });
  presence.beginLoad();
  expect(presence.finishLoad(snapshot)).toEqual(snapshot);
});

test("another session's newer selection takes precedence over a late PATCH response", async () => {
  const response = Promise.withResolvers<{ preference: string }>();
  const current: Partial<TeamSnapshot> = {};
  const update = (fields: Partial<TeamSnapshot>) => Object.assign(current, fields);
  const presence = teamPresence(
    new CoworkApi(vi.fn().mockReturnValue(response.promise)),
    update,
    new AbortController().signal,
  );
  const save = presence.select("team", "invisible");
  presence.receive({ type: "self.presence_updated", preference: "online" });
  response.resolve({ preference: "invisible" });
  await save;
  expect(current.my_presence_preference).toBe("online");
});
