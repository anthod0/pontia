import { initialLanguage, markUsed, rememberLanguage } from "./cache";
import { openMicrophone } from "./microphone";
import { rate } from "./detection";
import type { VoiceCommand, VoiceResult } from "./recognition";

export { supportsVoiceInput } from "./microphone";
export {
  downloadVoiceModels,
  initialLanguage,
  listVoiceModels,
  deleteVoicePack,
  clearVoiceModels,
} from "./cache";
export { packFor } from "./models";
export type VoiceState =
  | "idle"
  | "requesting"
  | "preparing"
  | "listening"
  | "switching"
  | "finalizing"
  | "inserted"
  | "denied"
  | "error";
export type VoiceEvent =
  | VoiceResult
  | { type: "state"; state: VoiceState }
  | { type: "level"; rms: number; seconds: number }
  | {
      type: "stopped";
      reason: "silence" | "no-speech" | "duration" | "buffer-full" | "manual" | "background";
    }
  | { type: "cancelled" };

let stopActive: (() => void) | undefined;

export class VoiceInput {
  private worker?: Worker;
  private mic?: AbortController;
  private idleTimer?: ReturnType<typeof setTimeout>;
  private releaseTimer?: ReturnType<typeof setTimeout>;
  private samples = 0;
  private lastVoice = 0;
  private waitingSince = 0;
  private noise: number[] = [];
  private retryable = false;
  private phase: VoiceState = "idle";
  get state() {
    return this.phase;
  }

  constructor(private emit: (event: VoiceEvent) => void) {}

  private transition(state: VoiceState) {
    this.phase = state;
    this.emit({ type: "state", state });
  }

  private send(command: VoiceCommand) {
    this.worker?.postMessage(
      command,
      command.type === "audio" ? [command.frame.buffer as ArrayBuffer] : [],
    );
  }

  async start() {
    if (this.mic || this.phase === "finalizing") return;
    stopActive?.();
    this.release();
    stopActive = () => this.stop();
    this.samples = this.lastVoice = this.waitingSince = 0;
    this.noise = [];
    const mic = (this.mic = new AbortController());
    this.transition("requesting");
    try {
      document.addEventListener(
        "visibilitychange",
        () => {
          if (document.hidden) this.stop("background");
        },
        { signal: mic.signal },
      );
      window.addEventListener("pagehide", () => this.stop("background"), { signal: mic.signal });
      const device = await openMicrophone(
        mic.signal,
        (frame) => {
          if (this.mic === mic) this.frame(frame, device);
        },
        () => this.error("Microphone disconnected"),
      );
      if (mic.signal.aborted) return;
      const worker = (this.worker = new Worker(new URL("./voice.worker.ts", import.meta.url), {
        type: "module",
      }));
      worker.onmessage = ({ data }: MessageEvent<VoiceResult>) => {
        if (worker === this.worker) this.result(data);
      };
      worker.onerror = (event) => {
        if (worker === this.worker) this.error(event.message);
      };
      this.transition("preparing");
      const locale = navigator.language;
      this.send({ type: "start", locale, language: initialLanguage(locale) });
    } catch (error) {
      if (mic.signal.aborted) return;
      if (error instanceof DOMException && error.name === "NotAllowedError") {
        this.release();
        this.transition("denied");
      } else this.error(String(error));
    }
  }

  private frame(frame: Float32Array, device: string) {
    let power = 0;
    for (const value of frame) power += value * value;
    const rms = Math.sqrt(power / frame.length);
    const db = 20 * Math.log10(rms + 1e-6);
    this.noise.push(db);
    if (this.noise.length > 125) this.noise.shift();
    const floor = [...this.noise].sort((a, b) => a - b)[Math.floor(this.noise.length * 0.1)];
    const voiced = db > Math.max(-55, Math.min(-32, floor + 12));
    this.samples += frame.length;
    if (voiced) this.lastVoice = this.samples;
    this.send({ type: "audio", frame, voiced });
    this.emit({ type: "level", rms, seconds: this.samples / rate });
    if (this.samples >= 600 * rate) this.stop("duration");
    else if (this.samples - this.lastVoice >= 10 * rate) {
      if (!this.lastVoice && this.noise.every((level) => level <= -120))
        this.error("No microphone signal: " + device);
      else this.stop(this.lastVoice ? "silence" : "no-speech");
    } else if (this.phase !== "listening" && this.samples - this.waitingSince >= 60 * rate)
      this.stop("buffer-full");
  }

  private result(event: VoiceResult) {
    switch (event.type) {
      case "error":
        this.error(event.message, event.retryable);
        return;
      case "confirmed":
        rememberLanguage(event.language);
        break;
      case "ready":
        markUsed(event.language);
        if (this.mic) this.transition("listening");
        break;
      case "switching":
        if (this.phase === "listening") this.waitingSince = this.samples;
        if (this.mic) this.transition("switching");
        break;
      case "complete":
        this.transition("inserted");
        this.idleTimer = setTimeout(() => this.transition("idle"), 1200);
        this.releaseTimer = setTimeout(() => this.release(), 120000);
        break;
    }
    this.emit(event);
  }

  stop(reason: Extract<VoiceEvent, { type: "stopped" }>["reason"] = "manual") {
    if (!this.mic) return;
    if (!this.worker) {
      this.cancel();
      return;
    }
    this.closeMic();
    this.transition("finalizing");
    this.emit({ type: "stopped", reason });
    this.send({ type: "stop" });
  }

  private closeMic() {
    if (this.mic) stopActive = undefined;
    this.mic?.abort();
    this.mic = undefined;
  }

  private error(message: string, retryable = false) {
    this.closeMic();
    if (!retryable) this.release();
    this.retryable = retryable;
    this.transition("error");
    this.emit({ type: "error", message, retryable });
  }

  retry() {
    if (!this.retryable) return this.start();
    this.retryable = false;
    this.transition("finalizing");
    this.send({ type: "retry" });
  }

  cancel() {
    this.release();
    this.transition("idle");
    this.emit({ type: "cancelled" });
  }

  private release() {
    this.closeMic();
    clearTimeout(this.idleTimer);
    clearTimeout(this.releaseTimer);
    this.worker?.terminate();
    this.worker = undefined;
    this.retryable = false;
  }
}
