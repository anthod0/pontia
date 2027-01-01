import { view } from "./frame";
import { MiB } from "./flow";
export const maxMessage = 4 * MiB;
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function check(kind: number, n: number, max: number) {
  if (n > max) throw new RangeError("Message too large");
  if (kind < 1 || kind > 5 || (kind >= 3 && n > 125) || (kind === 5 && n === 1))
    throw Error("Bad WS frame");
}

function unpack(kind: number, data: Uint8Array) {
  if (kind === 1) return { kind, data: utf8.decode(data) };
  if (kind === 5 && data.length) {
    const code = view(data).getUint16(0);
    if (
      !(
        (code >= 1000 && code <= 1013 && ![1004, 1005, 1006].includes(code)) ||
        (code >= 3000 && code <= 4999)
      )
    )
      throw Error("Invalid close code");
    return { kind, code, data: utf8.decode(data.subarray(2)) };
  }
  return { kind, data };
}

export function wsFrame(kind: number, data: Uint8Array, max = maxMessage) {
  check(kind, data.length, max);
  unpack(kind, data);
  const b = new Uint8Array(5 + data.length);
  b[0] = kind;
  view(b).setUint32(1, data.length);
  b.set(data, 5);
  return b;
}

export function closeFrame(code: number, reason = "") {
  const bytes = new TextEncoder().encode(reason);
  const b = new Uint8Array(2 + bytes.length);
  view(b).setUint16(0, code);
  b.set(bytes, 2);
  return wsFrame(5, b);
}

export class WsDecoder {
  private header = new Uint8Array(5);
  private used = 0;
  private partial?: Uint8Array;
  constructor(private max = maxMessage) {}
  get pending() {
    return this.used !== 0;
  }

  *push(b: Uint8Array): Generator<ReturnType<typeof unpack>> {
    while (b.length) {
      if (this.used < 5) {
        const n = Math.min(b.length, 5 - this.used);
        this.header.set(b.subarray(0, n), this.used);
        this.used += n;
        b = b.subarray(n);
        if (this.used < 5) return;
      }
      const kind = this.header[0],
        size = view(this.header).getUint32(1);
      check(kind, size, this.max);
      const n = Math.min(size + 5 - this.used, b.length);
      const part = b.subarray(0, n);
      b = b.subarray(n);
      if (this.partial || n !== size) {
        this.partial ??= new Uint8Array(size);
        this.partial.set(part, this.used - 5);
        this.used += n;
        if (this.used < size + 5) return;
      }
      const payload = this.partial ?? part;
      this.used = 0;
      this.partial = undefined;
      yield unpack(kind, payload);
    }
  }
}
