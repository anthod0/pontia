import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { HostDevice } from "../../src/device/hostContext";
import { watchTeamBots } from "../../src/modes/public/cowork/localSync";
import { openBotChatStream } from "../../src/services/botChatStream";
import { cowork } from "../../src/modes/public/cowork/client";

vi.mock("../../src/services/botChatStream", () => ({ openBotChatStream: vi.fn() }));
vi.mock("../../src/modes/public/cowork/client", () => ({ cowork: vi.fn() }));

const binding = {
  id: "public",
  local_bot_id: "bot",
  device_id: "device",
  owner_user_id: "me",
  work_status: "offline",
};
const getBotMessages = vi.fn();
const device = {
  id: "device",
  state: "online",
  coworkEnabled: true,
  runtime: { api: { getBotMessages } },
} as unknown as HostDevice;
const changes = () =>
  vi
    .mocked(cowork)
    .mock.calls.filter(([, body]) => body)
    .map(([path, body, options]) => [path, options?.method, body]);
const update = () => vi.mocked(openBotChatStream).mock.calls[0][2]({ type: "changed" });
const advance = () => vi.advanceTimersByTimeAsync(300);
function setup(status = "offline") {
  const bot = { ...binding, work_status: status };
  vi.mocked(cowork).mockImplementation(async (path) =>
    path.endsWith("/snapshot")
      ? {
          bots: [bot, { ...bot, id: "foreign", owner_user_id: "someone" }],
          my_default_bot: { bot },
        }
      : {},
  );
}
beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(openBotChatStream).mockReturnValue(() => {});
  getBotMessages.mockResolvedValue({ status: { kind: "idle" } });
  setup();
});
afterEach(() => vi.useRealTimers());

test("coalesces Bot updates and reports transitions without sending helper details", async () => {
  const stop = watchTeamBots("team", "me", [device]);
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "working", title: "private task" } });
  update();
  update();
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "processing" } });
  update();
  await advance();
  getBotMessages.mockResolvedValue({ status: { kind: "idle" } });
  update();
  await advance();
  expect(changes()).toEqual(
    ["idle", "processing", "idle"].map((work_status) => [
      "/teams/team/bots/public/status",
      "PUT",
      { work_status },
    ]),
  );
  expect(getBotMessages).toHaveBeenCalledTimes(4);
  stop();
});

test("a confirmed disconnect reports offline once", async () => {
  setup("processing");
  const stop = watchTeamBots("team", "me", [{ ...device, state: "offline", runtime: null }]);
  await advance();
  expect(changes()).toEqual([
    ["/teams/team/bots/public/status", "PUT", { work_status: "offline" }],
  ]);
  expect(openBotChatStream).not.toHaveBeenCalled();
  stop();
});

test("stopping a watcher discards stale device reads", async () => {
  let finish!: (page: object) => void;
  getBotMessages.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const stop = watchTeamBots("team", "me", [device]);
  await advance();
  stop();
  finish({ status: { kind: "processing" } });
  await advance();
  expect(changes()).toEqual([]);
});

test("skips a disabled device even when the team snapshot still lists its bot", async () => {
  setup("processing");
  const stop = watchTeamBots("team", "me", [{ ...device, coworkEnabled: false }]);
  await advance();
  expect(changes()).toEqual([]);
  expect(getBotMessages).not.toHaveBeenCalled();
  expect(openBotChatStream).not.toHaveBeenCalled();
  stop();
});
