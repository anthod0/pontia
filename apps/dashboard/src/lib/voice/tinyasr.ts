// tinyasr and tinylid, Copyright (c) 2026 dkaraush, GPL-3.0-or-later.
// Adapted from https://github.com/dkaraush/tinyasr/tree/39021c5/web
interface Word {
  text: string;
  join: boolean;
}
type Result =
  | { type: "commit" | "replace"; words: Word[] }
  | { type: "partial"; open: Word[]; tail: Word[] }
  | { type: "eou" };
export interface Transcript {
  committed: string;
  partial: string;
}
export interface Prediction {
  language: string;
  probability: number;
}

function words(items: Word[], prefix: string) {
  let text = "";
  for (const word of items) {
    if ((prefix || text) && !word.join && !word.text.startsWith("\n")) text += " ";
    text += word.text;
  }
  return text;
}

export class TinyAsr {
  private x: WebAssembly.Exports & { memory: WebAssembly.Memory } & Record<
      string,
      (...args: number[]) => number
    >;
  private lid: number;
  private languages: string[];
  private model = 0;
  private session = 0;
  private text: Transcript = { committed: "", partial: "" };

  constructor(wasm: Uint8Array<ArrayBuffer>, lid: Uint8Array) {
    const module = new WebAssembly.Module(wasm);
    this.x = new WebAssembly.Instance(module, { env: { now: () => performance.now() / 1000 } })
      .exports as typeof this.x;
    this.lid = this.withBuffer(lid, (p) => this.x.tinylid_load(p, lid.length));
    if (!this.lid) throw new Error("Invalid tinylid model");
    this.languages = Array.from({ length: this.x.tinylid_num_languages(this.lid) }, (_, i) =>
      this.string(this.x.tinylid_language(this.lid, i)),
    );
  }

  private string(p: number) {
    if (!p) throw new Error("Missing tinyasr result");
    const bytes = new Uint8Array(this.x.memory.buffer);
    return new TextDecoder().decode(bytes.subarray(p, bytes.indexOf(0, p)));
  }

  private withBuffer<T>(data: Uint8Array | Float32Array, run: (p: number) => T) {
    const p = this.x.tinyasr_alloc(data.byteLength);
    try {
      new Uint8Array(this.x.memory.buffer, p, data.byteLength).set(
        new Uint8Array(data.buffer, data.byteOffset, data.byteLength),
      );
      return run(p);
    } finally {
      this.x.tinyasr_dealloc(p, data.byteLength);
    }
  }

  predict(audio: Float32Array): Prediction[] {
    const output = new Float32Array(this.languages.length);
    return this.withBuffer(audio, (a) =>
      this.withBuffer(output, (o) => {
        this.x.tinylid_predict(this.lid, a, audio.length, 16000, 0, o);
        const probabilities = new Float32Array(this.x.memory.buffer, o, output.length);
        return this.languages
          .map((language, i) => ({ language, probability: probabilities[i] }))
          .sort((a, b) => b.probability - a.probability);
      }),
    );
  }

  start(code: string, pack: Uint8Array, vad: Uint8Array, para: Uint8Array) {
    const x = this.x;
    if (this.session) x.tinyasr_session_free(this.session);
    if (this.model) x.tinyasr_free(this.model);
    this.text = { committed: "", partial: "" };
    this.withBuffer(new Uint8Array(512), (err) => {
      this.model = this.withBuffer(pack, (a) =>
        this.withBuffer(vad, (v) => x.tinyasr_load(a, pack.length, v, vad.length, err, 512)),
      );
      if (
        !this.model ||
        !this.withBuffer(para, (p) => x.tinyasr_set_para(this.model, p, para.length, err, 512))
      )
        throw new Error(this.string(err));
      this.session = this.withBuffer(new TextEncoder().encode(code + "\0"), (l) =>
        x.tinyasr_session_new(this.model, l, x.tinyasr_clock(), 1, 0, err, 512),
      );
      if (!this.session) throw new Error(this.string(err));
    });
  }

  private read(pointer: number) {
    const results: Result[] = JSON.parse(this.string(pointer));
    for (const event of results) {
      if (event.type === "partial") {
        this.text.partial = words([...event.open, ...event.tail], this.text.committed);
      } else if (event.type !== "eou") {
        if (event.type === "replace") this.text.committed = "";
        this.text.committed += words(event.words, this.text.committed);
        this.text.partial = "";
      }
    }
    return results.some((event) => event.type !== "eou") ? { ...this.text } : undefined;
  }

  push(audio: Float32Array) {
    return this.withBuffer(audio, (p) =>
      this.read(this.x.tinyasr_session_push(this.session, p, audio.length)),
    );
  }

  finish() {
    this.read(this.x.tinyasr_session_finish(this.session));
    this.x.tinyasr_session_free(this.session);
    this.session = 0;
    return { ...this.text, partial: "" };
  }
}
