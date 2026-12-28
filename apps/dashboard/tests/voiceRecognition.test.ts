import { beforeEach, expect, it, vi } from "vitest";
import { Detection, frameSize, rate } from "../src/lib/voice/detection";
import { Recognition, type VoiceResult } from "../src/lib/voice/recognition";
import { baseAssets, packFor } from "../src/lib/voice/models";
import { readAsset } from "../src/lib/voice/cache";

const engine = vi.hoisted(() => ({
  start: vi.fn(),
  push: vi.fn(),
  finish: vi.fn(),
  predict: vi.fn(),
}));
vi.mock("../src/lib/voice/cache", () => ({ readAsset: vi.fn() }));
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
const load = vi.mocked(readAsset);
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
async function feed(count: number) {
  for (let i = 0; i < count; i++) await run.audio(frame, true);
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

it.each([baseAssets[0], en])("fails if $key was evicted before startup", async (missing) => {
  load.mockImplementation(async (asset) => (asset === missing ? undefined : bytes));
  await expect(run.start()).rejects.toThrow("Missing voice asset");
  expect(engine.start).not.toHaveBeenCalled();
});

it("continues with the current decoder when the detected pack is absent", async () => {
  load.mockImplementation(async (asset) => (asset === zh ? undefined : bytes));
  await run.start();
  await feed(26);
  await run.stop();
  expect(engine.start).toHaveBeenCalledExactlyOnceWith("en", bytes, bytes, bytes);
  expect(engine.push).toHaveBeenCalledTimes(26);
  expect(events.some((event) => event.type === "confirmed")).toBe(false);
  expect(events.at(-1)?.type).toBe("complete");
});

it("switches to a cached language and corrects the transcript", async () => {
  await run.start();
  await feed(26);
  expect(engine.start).toHaveBeenLastCalledWith("zh-Hant", bytes, bytes, bytes);
  expect(events).toContainEqual({ type: "confirmed", language: "zh" });
  expect(events.at(-1)?.type).toBe("transcript");
});

it("reuses a shared local pack when changing decoders", async () => {
  engine.predict.mockReturnValue(predicted("ru", 0.95));
  await run.start();
  await feed(25);
  expect(load.mock.calls.map(([asset]) => asset)).toEqual([...baseAssets, en]);
  expect(engine.start).toHaveBeenLastCalledWith("ru", bytes, bytes, bytes);
});
