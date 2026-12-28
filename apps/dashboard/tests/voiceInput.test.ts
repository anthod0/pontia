import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { VoiceInput, type VoiceEvent } from "../src/lib/voice";
import { openMicrophone, pcmFrames } from "../src/lib/voice/microphone";
import type { VoiceResult } from "../src/lib/voice/recognition";

vi.mock("../src/lib/voice/microphone", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../src/lib/voice/microphone")>()),
  openMicrophone: vi.fn(),
}));
const mic = vi.mocked(openMicrophone);
const events: VoiceEvent[] = [];
const postMessage = vi.fn(),
  terminate = vi.fn();
let input: VoiceInput;
let result: (event: VoiceResult) => void;
beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  mic.mockResolvedValue("Default");
  events.length = 0;
  input = new VoiceInput(
    (event) => events.push(event),
    () => true,
  );
  vi.stubGlobal(
    "Worker",
    class {
      postMessage = postMessage;
      terminate = terminate;
      onmessage!: (message: { data: VoiceResult }) => void;
      constructor() {
        result = (data) => this.onmessage({ data });
      }
    },
  );
});
afterEach(() => {
  input.cancel();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  localStorage.clear();
});

it("refuses a draft before startup and rechecks when microphone permission returns", async () => {
  let draft = "typed";
  input = new VoiceInput(vi.fn(), () => !draft);
  await input.start("en");
  expect(mic).not.toHaveBeenCalled();
  draft = "";
  const start = input.start("en");
  draft = "typed while waiting";
  await start;
  expect(input.state).toBe("idle");
  expect(mic.mock.calls[0][0].aborted).toBe(true);
  expect(postMessage).not.toHaveBeenCalled();
});

it("waits for permission before loading, then stops the mic immediately before finalizing", async () => {
  const start = input.start("en");
  expect(input.state).toBe("requesting");
  expect(postMessage).not.toHaveBeenCalled();
  await start;
  expect(input.state).toBe("preparing");
  expect(postMessage).toHaveBeenCalledWith(expect.objectContaining({ type: "start" }), []);
  input.stop();
  expect(mic.mock.calls[0][0].aborted).toBe(true);
  expect(input.state).toBe("finalizing");
  expect(terminate).not.toHaveBeenCalled();
  result({ type: "ready", language: "en" });
  expect(input.state).toBe("finalizing");
  result({ type: "complete", text: { committed: "hello", partial: "" } });
  expect(input.state).toBe("inserted");
  vi.advanceTimersByTime(1200);
  expect(input.state).toBe("idle");
  expect(terminate).toHaveBeenCalledOnce();
});

it("handles permission denial, a cancelled prompt and late results", async () => {
  mic.mockRejectedValueOnce(new DOMException("denied", "NotAllowedError"));
  await input.start("en");
  expect(input.state).toBe("denied");
  const retry = input.start("en");
  input.cancel();
  await retry;
  expect(postMessage).not.toHaveBeenCalled();
  await input.start("en");
  result({ type: "ready", language: "en" });
  expect(input.state).toBe("listening");
  input.cancel();
  result({ type: "complete", text: { committed: "old", partial: "" } });
  expect(input.state).toBe("idle");
  expect(events.at(-1)?.type).toBe("cancelled");
});

it("releases the mic and worker after a recognition failure", async () => {
  await input.start("en");
  result({ type: "error", message: "failed" });
  expect(input.state).toBe("error");
  expect(mic.mock.calls[0][0].aborted).toBe(true);
  expect(terminate).toHaveBeenCalledOnce();
});

it("stops another composer first and stops when leaving the page", async () => {
  await input.start("en");
  const next = new VoiceInput(vi.fn(), () => true);
  await next.start("en");
  expect(input.state).toBe("finalizing");
  window.dispatchEvent(new Event("pagehide"));
  expect(next.state).toBe("finalizing");
  next.cancel();
});

it.each([
  ["silence", 250],
  ["no-speech", 250],
  ["duration", 15000],
] as const)("auto-stops for %s at the frame boundary", async (reason, count) => {
  await input.start("en");
  const frame = mic.mock.calls[0][1];
  const sound = new Float32Array(640).fill(0.2);
  const quiet = new Float32Array(640).fill(0.0001);
  if (reason === "silence") frame(sound);
  const samples = reason === "silence" || reason === "no-speech" ? quiet : sound;
  for (let i = 1; i < count; i++) frame(samples);
  expect(mic.mock.calls[0][0].aborted).toBe(false);
  frame(samples);
  expect(events.at(-1)).toEqual({ type: "stopped", reason });
  expect(input.state).toBe("finalizing");
});

it.each([44100, 48000, 16000])("resamples %i Hz across callback boundaries", (sampleRate) => {
  const frames: Float32Array[] = [];
  const feed = pcmFrames(sampleRate, (frame) => frames.push(frame));
  const data = new Float32Array(sampleRate).fill(0.125);
  for (let i = 0; i < data.length; i += 128) feed(data.subarray(i, i + 128));
  expect(frames).toHaveLength(25);
  expect(
    frames.every((frame) => frame.length === 640 && frame.every((value) => value === 0.125)),
  ).toBe(true);
});
