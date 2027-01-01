import { expect, test } from "bun:test";
import { Ledger, Writer, Streams, chunkSize, lateCancel, KiB, MiB } from "../src/mux/flow";
import { frame, Kind } from "../src/mux/frame";
import { Pool } from "../src/mux/protocol";

test("aggregate response windows shrink, exhaust, release", () => {
  const streams = new Streams();
  const windows = new Set<number>();
  let sum = 0;
  while (true) {
    const slot = streams.allocate(Pool.PreviewHttp, 256);
    if (!slot) break;
    expect(slot.id).toBeGreaterThan(0);
    windows.add(slot.credit / KiB);
    sum += slot.credit;
    streams.active.set(slot.id, { pool: Pool.PreviewHttp, ledger: new Ledger(0, slot.credit) });
  }

  expect(sum).toBe(16 * MiB);
  expect(windows).toEqual(new Set([256, 128, 64]));
  expect(streams.allocate(Pool.E2e, 256)).toBeUndefined();
  streams.active.clear();
  expect(streams.allocate(Pool.E2e, 256)).toBeDefined();
});

test("pool isolation, peer limit, webhook rate", () => {
  for (const [pool, max] of [
    [Pool.E2e, 64],
    [Pool.Webhook, 16],
    [Pool.PreviewWs, 32],
    [Pool.PreviewHttp, 128],
  ]) {
    const s = new Streams();
    for (let i = 0; i < max; i++) s.active.set(i, { pool, ledger: new Ledger(0, 65536) });
    expect(s.allocate(pool, 256)).toBeUndefined();
    expect(s.allocate(pool === 1 ? 2 : 1, max)).toBeUndefined();
    expect(s.allocate(pool === 1 ? 2 : 1, 256)).toBeDefined();
  }
  const s = new Streams();
  for (let i = 0; i < 32; i++) expect(s.allocate(Pool.Webhook, 256, 1000)).toBeDefined();
  expect(s.allocate(Pool.Webhook, 256, 1999)).toBeUndefined();
  expect(s.allocate(Pool.Webhook, 256, 2000)).toBeDefined();
});

test("half-window grants, flow violations, chunk and late response rules", () => {
  const l = new Ledger(0, 65536);
  expect(l.receive(65537)).toBeFalse();
  expect(l.receive(65536)).toBeTrue();
  expect(l.consume(32767)).toBe(0);
  expect(l.consume(1)).toBe(32768);
  expect(l.grant(0)).toBeFalse();
  expect(l.grant(4 * MiB)).toBeTrue();
  expect(l.grant(1)).toBeFalse();
  expect(chunkSize(65557, 70000, 70000)).toBe(65557);
  expect(chunkSize(70000, 70000, 70000)).toBe(65536);
  for (const kind of [Kind.Data, Kind.Reset, Kind.End, Kind.Credit, Kind.Response])
    expect(lateCancel(frame(kind, 1))).toBe(kind === Kind.Response);
  expect(lateCancel(frame(Kind.Response, 1, 200, undefined, true))).toBeFalse();
});

test("control bypass and round robin", async () => {
  const writer = new Writer(),
    order: number[] = [];
  await new Promise<void>((done) => {
    writer.enqueue(1, () => {
      order.push(1);
      writer.enqueue(1, () => {
        order.push(1);
        done();
      });
    });
    writer.enqueue(2, () => order.push(2));
    order.push(0);
  });
  expect(order).toEqual([0, 1, 2, 1]);
});
