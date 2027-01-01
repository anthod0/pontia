import { Kind, MAX_WINDOW, type Frame } from "./frame";
import { Pool } from "./protocol";

export const KiB = 1024,
  MiB = 1024 * KiB;

export function chunkSize(bytes: number, credit: number, max: number) {
  return Math.min(bytes <= 68 * KiB ? bytes : 64 * KiB, credit, max);
}

export function lateCancel(f: Frame) {
  return f.kind === Kind.Response && !f.flag;
}

export class Ledger {
  rx: number;
  consumed = 0;
  constructor(
    public tx: number,
    readonly initial: number,
  ) {
    this.rx = initial;
  }

  grant(n: number) {
    if (n <= 0 || this.tx + n > MAX_WINDOW) return false;
    this.tx += n;
    return true;
  }

  receive(n: number) {
    if (n > this.rx) return false;
    this.rx -= n;
    return true;
  }

  consume(n: number) {
    this.consumed += n;
    if (this.consumed < Math.max(this.initial / 2, 32 * KiB)) return 0;
    const grant = this.consumed;
    this.rx += grant;
    this.consumed = 0;
    return grant;
  }
}

const caps = [0, 64, 16, 128, 32];

export class Streams<T extends { pool: Pool; ledger: Ledger }> {
  readonly active = new Map<number, T>();
  private start = 0;
  private requests = 0;
  private next = crypto.getRandomValues(new Uint32Array(1))[0] || 1;
  allocate(pool: Pool, max: number, now = Date.now()) {
    if (this.active.size >= Math.min(max, 240)) return;
    let remaining = 16 * MiB,
      count = 0;
    for (const s of this.active.values()) {
      remaining -= s.ledger.initial;
      if (s.pool === pool) count++;
    }
    if (remaining < 64 * KiB || count >= caps[pool]) return;
    if (pool === Pool.Webhook) {
      if (now - this.start >= 1000) {
        this.start = now;
        this.requests = 0;
      }
      if (this.requests >= 32) return;
      this.requests++;
    }
    let id;
    do {
      id = this.next;
      this.next = (id + 1) >>> 0 || 1;
    } while (this.active.has(id));
    return { id, credit: (remaining >= 4 * MiB ? 256 : remaining >= 2 * MiB ? 128 : 64) * KiB };
  }
}

// Control frames bypass this queue. Each ready upload gets one slice per turn.

export class Writer {
  private ready = new Map<number, () => void>();
  private scheduled = false;
  enqueue(id: number, write: () => void) {
    this.ready.set(id, write);
    if (this.scheduled) return;
    this.scheduled = true;
    queueMicrotask(() => {
      this.scheduled = false;
      const round = this.ready;
      this.ready = new Map();
      for (const send of round.values()) send();
    });
  }
}
