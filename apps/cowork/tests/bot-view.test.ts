import { expect, mock, spyOn, test } from "bun:test";
import { botView } from "../src/bot-view";

test("an empty team without a default Bot skips the device query", async () => {
  const prepare = mock();
  await botView({ prepare } as unknown as D1Database, "owner", [null]);
  expect(prepare).not.toHaveBeenCalled();
});

test("Bots sharing a device use one lease, inclusive of the 180-second boundary", async () => {
  const now = Date.parse("2026-12-05T00:03:00.000Z");
  const all = mock(async () => ({
    results: [
      { id: "live", last_heartbeat_at: new Date(now - 180_000).toISOString() },
      { id: "expired", last_heartbeat_at: new Date(now - 180_001).toISOString() },
    ],
  }));
  const bind = mock(() => ({ all }));
  const prepare = mock(() => ({ bind }));
  const bot = {
    owner_user_id: "owner",
    device_id: "live",
    local_bot_id: "helper",
    work_status: "idle" as const,
  };
  const sibling = { ...bot, local_bot_id: "sibling", work_status: "offline" as const };
  const expired = { ...bot, device_id: "expired" };
  const clock = spyOn(Date, "now").mockReturnValue(now);
  try {
    const view = await botView({ prepare } as unknown as D1Database, "owner", [
      bot,
      sibling,
      expired,
    ]);
    expect([bot, sibling, expired].map(view).map((b) => b.work_status)).toEqual([
      "idle",
      "offline",
      "offline",
    ]);
    expect(bind).toHaveBeenCalledWith(JSON.stringify(["live", "expired"]));
    expect(all).toHaveBeenCalledTimes(1);
  } finally {
    clock.mockRestore();
  }
});
