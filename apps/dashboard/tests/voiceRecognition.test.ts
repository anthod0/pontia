import { beforeEach, expect, it, vi } from "vitest";
import { Detection, frameSize, rate } from "../src/lib/voice/detection";
import { Recognition, type VoiceResult } from "../src/lib/voice/recognition";
import { baseAssets, packFor, type Asset } from "../src/lib/voice/models";
import { loadAsset } from "../src/lib/voice/cache";

const engine = vi.hoisted(() => ({
  start: vi.fn(),
  push: vi.fn(),
  finish: vi.fn(),
  predict: vi.fn(),
}));
vi.mock("../src/lib/voice/cache", () => ({ loadAsset: vi.fn() }));
vi.mock("../src/lib/voice/tinyasr", () => ({
  TinyAsr: class {
    constructor() {
      return engine;
    }
  },
}));
const events: VoiceResult[] = [];
const frame = new Float32Array(frameSize).fill(0.5);
const predicted = (language: string, probability: number) => [{ language, probability }];
const en = packFor("en")!,
  zh = packFor("zh")!;
const bytes = new Uint8Array(2);
const load = vi.mocked(loadAsset);
let run: Recognition;
beforeEach(() => {
  vi.resetAllMocks();
  events.length = 0;
  engine.push.mockReturnValue({ committed: "", partial: "test" });
  engine.finish.mockReturnValue({ committed: "test", partial: "" });
  engine.predict.mockReturnValue(predicted("zh", 0.9));
  load.mockResolvedValue(bytes);
  run = new Recognition("en", "zh-TW", (event) => events.push(event));
});
function feed(count: number) {
  for (let i = 0; i < count; i++) run.audio(frame, true);
}

it("runs each stage on speech only and resists switching after confirmation", () => {
  const detector = new Detection();
  const frames: Float32Array[] = [];
  const predict = vi
    .fn()
    .mockReturnValueOnce(predicted("zh", 0.84))
    .mockReturnValueOnce(predicted("en", 0.75))
    .mockReturnValueOnce(predicted("zh", 0.79))
    .mockReturnValueOnce(predicted("zh", 0.8))
    .mockReturnValueOnce(predicted("other", 0.99));
  const changes = [];
  for (let i = 0; i < 600; i++) {
    frames.push(frame);
    detector.collect(frames, i >= 100);
    const change = detector.check(predict, false);
    if (change) changes.push(change.language);
  }
  expect(predict.mock.calls.map(([audio]) => audio.length / rate)).toEqual([1, 2, 5, 10, 20]);
  expect(changes).toEqual(["en", "zh"]);
  detector.check(predict, true);
  expect(predict).toHaveBeenCalledTimes(5);
});

it.each([
  [12, 0.8, false],
  [13, 0.39, false],
  [13, 0.4, true],
  [751, 0.45, false],
])("applies stop fallback for %i frames at %f", (count, probability, move) => {
  const detector = new Detection();
  const frames: Float32Array[] = [];
  for (let i = 0; i < count; i++) {
    frames.push(frame);
    detector.collect(frames, true);
  }
  const result = detector.check(() => predicted("zh", probability), true);
  expect(!!result).toBe(move);
  if (move) expect(result).toEqual({ language: "zh", confirmed: false });
});

it.each([baseAssets[0], en])(
  "counts only the missing asset $key in download progress",
  async (missing) => {
    load.mockImplementation(async (asset, _signal, progress) => {
      if (asset === missing) {
        progress(0);
        progress(asset.bytes);
      }
      return bytes;
    });
    run.start();
    await vi.waitFor(() => expect(engine.start).toHaveBeenCalledOnce());
    expect(events.filter((event) => event.type === "progress")).toEqual(
      [0, missing.bytes].map((loaded) => ({
        type: "progress",
        language: "en",
        loaded,
        total: missing.bytes,
        packLoaded: missing === en ? loaded : 0,
        packBytes: missing === en ? en.bytes : 0,
      })),
    );
  },
);

it("starts all downloads together and preempts the initial pack even after stop", async () => {
  load.mockImplementation(async (asset, signal, progress) => {
    if (asset === en)
      return new Promise((_, reject) =>
        signal.addEventListener("abort", () => reject(signal.reason)),
      );
    progress(asset.bytes);
    return bytes;
  });
  run.start();
  expect(load.mock.calls.map(([file]) => file)).toEqual([...baseAssets, en]);
  feed(25);
  run.stop();
  await vi.waitFor(() => expect(engine.finish).toHaveBeenCalledOnce());
  expect(load.mock.calls[4][1].aborted).toBe(true);
  expect(load.mock.calls[5][0]).toBe(zh);
  expect(engine.start).toHaveBeenCalledExactlyOnceWith("zh-Hant", bytes, bytes, bytes);
  expect(engine.push).toHaveBeenCalledTimes(25);
  expect(events).toContainEqual(
    expect.objectContaining({
      type: "progress",
      loaded: baseAssets.reduce((n, file) => n + file.bytes, zh.bytes),
    }),
  );
});

it("replays the entire recording including frames collected during switching", async () => {
  const waiting = Promise.withResolvers<typeof bytes>();
  load.mockImplementation(async (asset: Asset) => (asset === zh ? waiting.promise : bytes));
  run.start();
  await vi.waitFor(() => expect(engine.start).toHaveBeenCalledOnce());
  feed(30);
  expect(engine.push).toHaveBeenCalledTimes(24);
  expect(events.at(-1)).toEqual({ type: "switching", language: "zh" });
  waiting.resolve(bytes);
  await vi.waitFor(() => expect(engine.push).toHaveBeenCalledTimes(24 + 30));
  expect(events).toContainEqual({ type: "replace", text: { committed: "", partial: "test" } });
  run.stop();
  expect(events.at(-1)?.type).toBe("complete");
});

it("keeps the existing transcript and catches up after an offline switch", async () => {
  load.mockImplementation(async (asset) => {
    if (asset === zh) throw new TypeError("offline");
    return bytes;
  });
  run.start();
  await vi.waitFor(() => expect(engine.start).toHaveBeenCalledOnce());
  feed(26);
  run.stop();
  await vi.waitFor(() => expect(engine.finish).toHaveBeenCalledOnce());
  expect(engine.push).toHaveBeenCalledTimes(26);
  expect(events).toContainEqual({ type: "unavailable", language: "zh" });
  expect(events.some((event) => event.type === "replace")).toBe(false);
});

it("retains PCM for retry without opening a second microphone", async () => {
  load.mockRejectedValueOnce(new Error("failed"));
  run.start();
  feed(10);
  await vi.waitFor(() => expect(events.at(-1)?.type).toBe("error"));
  run.retry();
  await vi.waitFor(() => expect(engine.finish).toHaveBeenCalledOnce());
  expect(engine.push).toHaveBeenCalledTimes(10);
});

it("does not restart a shared pack download when the decoder changes", async () => {
  const waiting = Promise.withResolvers<typeof bytes>();
  load.mockImplementation(async (asset) => (asset === en ? waiting.promise : bytes));
  engine.predict.mockReturnValue(predicted("ru", 0.95));
  run.start();
  feed(25);
  await vi.waitFor(() => expect(engine.predict).toHaveBeenCalledOnce());
  expect(load).toHaveBeenCalledTimes(5);
  expect(load.mock.calls[4][1].aborted).toBe(false);
  waiting.resolve(bytes);
  await vi.waitFor(() =>
    expect(engine.start).toHaveBeenCalledExactlyOnceWith("ru", bytes, bytes, bytes),
  );
});
