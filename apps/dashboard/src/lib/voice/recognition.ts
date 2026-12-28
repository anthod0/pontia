import { readAsset } from "./cache";
import { Detection } from "./detection";
import { baseAssets, packFor, sessionCode, type Asset } from "./models";
import { TinyAsr, type Transcript } from "./tinyasr";

export type VoiceCommand =
  | { type: "start"; language: string; locale: string }
  | { type: "audio"; frame: Float32Array; voiced: boolean }
  | { type: "stop" };
export type VoiceResult =
  | { type: "ready" | "confirmed"; language: string }
  | { type: "transcript" | "complete"; text: Transcript }
  | { type: "error"; message: string };

async function requiredAsset(asset: Asset) {
  const bytes = await readAsset(asset);
  if (!bytes) throw new Error("Missing voice asset: " + asset.key);
  return bytes;
}

export class Recognition {
  private detection = new Detection();
  private frames: Float32Array[] = [];
  private engine!: TinyAsr;
  private vad!: Uint8Array;
  private para!: Uint8Array;
  private pack!: Uint8Array;

  constructor(
    private language: string,
    private locale: string,
    private emit: (result: VoiceResult) => void,
  ) {}

  async start() {
    const [wasm, lid, vad, para, pack] = await Promise.all(
      [...baseAssets, packFor(this.language)!].map(requiredAsset),
    );
    this.engine = new TinyAsr(wasm, lid);
    this.vad = vad;
    this.para = para;
    this.select(this.language, pack);
  }

  private select(language: string, pack: Uint8Array) {
    this.engine.start(sessionCode(language, this.locale), pack, this.vad, this.para);
    this.language = language;
    this.pack = pack;
    this.emit({ type: "ready", language });
  }

  private async detect(stop: boolean) {
    const result = this.detection.check((audio) => this.engine.predict(audio), stop);
    if (!result) return;
    const { language } = result;
    if (language !== this.language) {
      const asset = packFor(language)!;
      const pack = asset === packFor(this.language) ? this.pack : await readAsset(asset);
      if (!pack) return;
      this.select(language, pack);
      // A different local decoder needs the utterance prefix to correct the preview.
      let text: Transcript | undefined;
      for (const frame of this.frames) text = this.engine.push(frame) ?? text;
      this.emit({ type: "transcript", text: text ?? { committed: "", partial: "" } });
    }
    if (result.confirmed) this.emit({ type: "confirmed", language });
  }

  async audio(frame: Float32Array, voiced: boolean) {
    const text = this.engine.push(frame);
    if (text) this.emit({ type: "transcript", text });
    if (this.detection.done) return;
    this.frames.push(frame);
    this.detection.collect(this.frames, voiced);
    await this.detect(false);
    if (this.detection.done) this.frames = [];
  }

  async stop() {
    await this.detect(true);
    this.emit({ type: "complete", text: this.engine.finish() });
  }
}
