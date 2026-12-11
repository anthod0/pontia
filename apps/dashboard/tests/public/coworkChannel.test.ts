import { CoworkApi } from "../../src/features/cowork/api";
import { expect, test, vi } from "vitest";
import { mentionCandidates, sendChannelMessage } from "../../src/features/cowork/Composer.svelte";
import { closeReason, requestIdentity } from "../../src/features/cowork/MessageRow.svelte";
import type { Members, SelfTriggerRequest } from "../../src/features/cowork/types";
import type { DashboardHost } from "../../src/device/hostContext";
import type { useCowork } from "../../src/features/cowork/context";

const members: Members = {
  members: ["Amy", "Bo", "Dave", "Eve", "Faye"].map((display_name) => ({
    user_id: display_name,
    display_name,
    role: "member",
  })),
  bots: [
    {
      id: "public",
      name: "Ada",
      owner_user_id: "Amy",
      work_status: "processing",
      avatar_shape: null,
      avatar_color: null,
    },
  ],
};

test("mentions mix public bots and humans, prioritize online names, and filter before limiting", () => {
  const online = ["Bo", "Dave"];
  expect(mentionCandidates(members, online, "Bo", "").map((c) => c.name)).toEqual([
    "Ada",
    "Bo",
    "Dave",
    "Amy",
    "Eve",
  ]);
  expect(mentionCandidates(members, online, "Bo", "AY").map((c) => [c.kind, c.id])).toEqual([
    ["user", "Faye"],
  ]);
  expect(mentionCandidates(members, online, "Bo", "ada")[0]).toMatchObject({
    kind: "team_bot",
    tag: "Amy’s bot",
  });
});

test("DM mentions include the peer and both participants' bots", () => {
  const roster = {
    ...members,
    bots: [
      ...members.bots,
      { ...members.bots[0], id: "mine", owner_user_id: "Bo" },
      { ...members.bots[0], id: "other", owner_user_id: "Dave" },
    ],
  };
  expect(
    mentionCandidates(roster, [], "Bo", "", "Amy")
      .map((row) => row.id)
      .sort(),
  ).toEqual(["Amy", "mine", "public"]);
});

test("a proxy request always uses the member identity, even when its default bot is also public", () => {
  const target = requestIdentity(
    {
      request_id: "r",
      source_message_id: "m",
      latest_message_version: 1,
      status: "delivered",
      close_reason: null,
      mention_kind: "user",
      target_user_id: "Amy",
      target_team_bot_id: "public",
    },
    members,
  );
  expect(target.name).toBe("Amy");
  expect(target.bot).toBeUndefined();
});

test("sending delivers each self-trigger through the current host and preserves the offline outcome", async () => {
  const req: SelfTriggerRequest = {
    request_id: "a",
    target_device_id: "device",
    target_team_bot_id: "public",
    target_local_bot_id: "local",
    latest_message_version: 1,
  };
  const second = { ...req, request_id: "b" };
  const cowork = vi.fn().mockResolvedValue({ seq: 42, self_trigger_requests: [req, second] });
  const deliverSelfTrigger = vi
    .fn()
    .mockResolvedValueOnce({ delivered: true, localMessageId: "sent" })
    .mockResolvedValueOnce({ delivered: false, reason: "offline" });
  const access = { api: new CoworkApi(cowork), deliverSelfTrigger } as unknown as ReturnType<
    typeof useCowork
  >;
  const host = { devices: [] } as unknown as DashboardHost;
  const mentions = [
    { target_kind: "user" as const, target_id: "Amy" },
    { target_kind: "team_bot" as const, target_id: "public" },
  ];
  const result = await sendChannelMessage(access, host, "team", "general", "@Amy @Ada", mentions);
  expect(cowork).toHaveBeenCalledWith("/teams/team/channels/general/messages", {
    body: "@Amy @Ada",
    mentions,
  });
  expect(deliverSelfTrigger.mock.calls).toEqual([
    [host, "team", req],
    [host, "team", second],
  ]);
  expect(result.seq).toBe(42);
  expect(result.deliveries[1]).toEqual({ delivered: false, reason: "offline" });
});

test.each([
  ["rejected", "Dismissed"],
  ["withdrawn", "Withdrawn"],
  ["timeout", "Timed out"],
  ["source_deleted", "Original message deleted"],
  ["bot_unbound", "Bot removed"],
  ["sender_removed", "Sender left the team"],
  ["default_changed", "Default bot changed"],
  ["channel_archived", "Channel archived"],
])("formats the %s closure", (reason, label) => expect(closeReason(reason)).toBe(label));

test("edits and topic titles and opening posts are checked before the request", async () => {
  const request = vi.fn();
  const api = new CoworkApi(request);
  const secret = "sk-" + "1234567890abcdef";
  await expect(api.editMessage("team", "channel", "message", secret)).rejects.toThrow(
    "secret_detected",
  );
  await expect(
    api.createTopic("team", "channel", { name: "Review", body: secret, mentions: [] }),
  ).rejects.toThrow("secret_detected");
  await expect(
    api.createTopic("team", "channel", { name: secret, parent_message_id: "message" }),
  ).rejects.toThrow("secret_detected");
  expect(request).not.toHaveBeenCalled();
});
