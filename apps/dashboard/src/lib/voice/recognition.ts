import { loadAsset } from "./cache";
import { Detection } from "./detection";
import { baseAssets, packFor, sessionCode, type Asset } from "./models";
import { TinyAsr, type Transcript } from "./tinyasr";

export type VoiceCommand =
  | { type: "start"; language: string; locale: string }
  | { type: "audio"; frame: Float32Array; voiced: boolean }
  | { type: "stop" | "retry" };
export type VoiceResult =
  | {
      type: "progress";
      language: string;
      loaded: number;
      total: number;
      packLoaded: number;
      packBytes: number;
    }
  | { type: "ready" | "switching" | "confirmed" | "unavailable"; language: string }
  | { type: "transcript" | "replace" | "complete"; text: Transcript }
  | { type: "error"; message: string; retryable: boolean };

export class Recognition {
  private frames: Float32Array[] = [];
  private detection = new Detection();
  private engine?: TinyAsr;
  private base?: Promise<[TinyAsr, Uint8Array, Uint8Array]>;
  private controller = new AbortController();
  private download?: AbortController;
  private pending?: Asset;
  private loaded = new Map<Asset, number>();
  private current = "";
  private cursor = 0;
  private stopped = false;
  private failed = false;

  constructor(
    private language: string,
    private locale: string,
    private emit: (result: VoiceResult) => void,
  ) {}

  start() {
    const [wasm, lid, vad, para] = baseAssets.map((asset) =>
      this.load(asset, this.controller.signal),
    );
    const engine = Promise.all([wasm, lid]).then(([bytes, model]) => {
      const instance = new TinyAsr(bytes, model);
      this.engine = instance;
      if (!this.failed) this.detect();
      return instance;
    });
    this.base = Promise.all([engine, vad, para]);
    this.base.catch((error) => this.fail(error));
    void this.select(this.language);
  }

  private load(asset: Asset, signal: AbortSignal) {
    return loadAsset(asset, signal, (bytes) => {
      if (signal.aborted) return;
      this.loaded.set(asset, bytes);
      const pack = packFor(this.language)!;
      const files = (this.current ? [pack] : [...baseAssets, pack]).filter((file) =>
        this.loaded.has(file),
      );
      this.emit({
        type: "progress",
        language: this.language,
        loaded: files.reduce((n, file) => n + (this.loaded.get(file) ?? 0), 0),
        total: files.reduce((n, file) => n + file.bytes, 0),
        packLoaded: this.loaded.get(pack) ?? 0,
        packBytes: this.loaded.has(pack) ? pack.bytes : 0,
      });
    });
  }

  private async select(language: string) {
    this.language = language;
    const pack = packFor(language)!;
    if (this.current || this.frames.length) this.emit({ type: "switching", language });
    // Several decoders share one pack. Keep an in-flight download if only the code changed.
    if (this.pending === pack && language !== this.current) return;
    this.download?.abort();
    if (this.pending) this.loaded.delete(this.pending);
    this.pending = undefined;
    if (language === this.current) {
      this.emit({ type: "ready", language });
      return;
    }
    this.pending = pack;
    const controller = (this.download = new AbortController());
    try {
      const [[engine, vad, para], bytes] = await Promise.all([
        this.base!,
        this.load(pack, controller.signal),
      ]);
      if (controller.signal.aborted) return;
      this.pending = undefined;
      engine.start(sessionCode(this.language, this.locale), bytes, vad, para);
      const replay = !!this.current;
      this.current = this.language;
      this.cursor = 0;
      this.flush(replay, true);
    } catch (error) {
      if (controller.signal.aborted) return;
      if (this.pending && this.current && error instanceof TypeError) {
        this.pending = undefined;
        this.emit({ type: "unavailable", language: this.language });
        this.language = this.current;
        this.flush(false, true);
      } else this.fail(error);
    }
  }

  audio(frame: Float32Array, voiced: boolean) {
    if (this.stopped) return;
    this.frames.push(frame);
    this.detection.collect(this.frames, voiced);
    if (this.failed) return;
    this.detect();
    this.flush(false);
  }

  private detect() {
    if (!this.engine) return;
    const result = this.detection.check((audio) => this.engine!.predict(audio), this.stopped);
    if (!result) return;
    if (result.confirmed) this.emit({ type: "confirmed", language: result.language });
    if (result.language !== this.language) void this.select(result.language);
  }

  private flush(replay: boolean, ready = false) {
    if (!this.engine || this.current !== this.language) return;
    let text: Transcript | undefined;
    while (this.cursor < this.frames.length) {
      text = this.engine.push(this.frames[this.cursor++]) ?? text;
    }
    if (replay) this.emit({ type: "replace", text: text ?? { committed: "", partial: "" } });
    else if (text) this.emit({ type: "transcript", text });
    if (ready) this.emit({ type: "ready", language: this.current });
    if (this.stopped) {
      this.emit({ type: "complete", text: this.engine.finish() });
      this.frames = [];
      this.detection.clearAudio();
    }
  }

  stop() {
    if (this.failed) return;
    this.stopped = true;
    this.detect();
    this.flush(false);
  }

  fail(error: unknown) {
    if (this.failed) return;
    this.failed = true;
    this.controller.abort();
    this.download?.abort();
    this.emit({ type: "error", message: String(error), retryable: true });
  }

  retry() {
    const next = new Recognition(this.language, this.locale, this.emit);
    next.frames = this.frames;
    next.detection = this.detection;
    next.stopped = true;
    next.start();
    return next;
  }
}
