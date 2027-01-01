import { type Pool, filter, fits, methods, route, type Fields } from "./protocol";

export enum Kind {
  Hello = 1,
  GoAway,
  Ping,
  Open = 16,
  Response,
  Data,
  End,
  Reset,
  Credit,
}

export enum Reset {
  Cancel,
  Protocol,
  Flow,
  Overloaded,
  TooLarge,
  Idle,
  Internal,
  Shutdown,
}
export const MAX = 131072;
export const MAX_WINDOW = 4194304;
export type Frame = { kind: Kind; id: number; aux: number; flag: boolean; payload: Uint8Array };

export function frame(
  kind: Kind,
  id = 0,
  aux = 0,
  payload: Uint8Array = new Uint8Array(),
  flag = false,
): Frame {
  return { kind, id, aux, payload, flag };
}

export function view(b: Uint8Array) {
  return new DataView(b.buffer, b.byteOffset, b.length);
}

export function word(n: number) {
  const b = new Uint8Array(4);
  view(b).setUint32(0, n);
  return b;
}

export function encode(f: Frame) {
  const b = new Uint8Array(8 + f.payload.length);
  b[0] = f.kind;
  b[1] = Number(f.flag);
  view(b).setUint16(2, f.aux);
  view(b).setUint32(4, f.id);
  b.set(f.payload, 8);
  return b;
}
// A numeric result identifies the affected stream. Zero is connection-wide.

export function decode(b: Uint8Array): Frame | number {
  if (b.length < 8 || b.length > MAX) return 0;
  const [k, flag] = b,
    a = view(b).getUint16(2),
    id = view(b).getUint32(4),
    n = b.length - 8;
  if (k >= 1 && k <= 3 && id) return 0;
  if (flag > 1 || (flag && ![Kind.Ping, Kind.Open, Kind.Response, Kind.Data].includes(k)))
    return id;
  let valid = false;
  switch (k) {
    case Kind.Hello:
      valid = !a && n === 12;
      break;
    case Kind.GoAway:
      valid = a <= 3 && !n;
      break;
    case Kind.Ping:
      valid = !a && n === 8;
      break;
    case Kind.Open:
      valid = !!id && n >= 8;
      break;
    case Kind.Response:
      valid = !!id && a >= 200 && a <= 599 && n >= 6;
      break;
    case Kind.Data:
      valid = !!id && !a && (n > 0 || !!flag);
      break;
    case Kind.End:
      valid = !!id && !a && !n;
      break;
    case Kind.Reset:
      valid = !!id && a <= Reset.Shutdown && !n;
      break;
    case Kind.Credit:
      valid = !!id && !a && n === 4;
      break;
  }
  return valid ? frame(k, id, a, b.subarray(8), !!flag) : id;
}

export function hello(device = false) {
  const p = new Uint8Array(12),
    v = view(p);
  v.setUint32(0, MAX - 8);
  v.setUint32(4, device ? 262144 : 0);
  v.setUint16(8, device ? 256 : 240);
  return frame(Kind.Hello, 0, 0, p);
}

export function limits(f: Frame, device = true) {
  if (f.kind !== Kind.Hello || f.payload.length !== 12) return;
  const v = view(f.payload),
    payload = v.getUint32(0),
    credit = v.getUint32(4),
    streams = v.getUint16(8);
  if (
    payload >= 16384 &&
    payload <= MAX - 8 &&
    streams &&
    !v.getUint16(10) &&
    (device ? credit >= 262144 && credit <= MAX_WINDOW : credit === 0)
  )
    return { payload, credit, streams };
}

export function head(
  id: number,
  pool: Pool,
  credit: number,
  fields: Fields,
  end: boolean,
  target: { path: string; method: string } | number,
) {
  const reply = typeof target === "number";
  if (
    !fits(fields, pool) ||
    filter(fields, pool, reply, true).length !== fields.length ||
    credit < 0 ||
    credit > MAX_WINDOW ||
    (reply ? target < 200 || target > 599 : route(target.path, target.method) !== pool)
  )
    throw Error("Invalid mux head");
  const b = new Uint8Array(
    6 +
      (reply ? 0 : target.path.length + 2) +
      fields.reduce((n, [k, v]) => n + k.length + v.length + 4, 0),
  );
  const v = view(b);
  v.setUint32(0, credit);
  let offset = 4;
  function write(s: string) {
    v.setUint16(offset, s.length);
    offset += 2;
    for (let i = 0; i < s.length; i++) b[offset++] = s.charCodeAt(i);
  }
  if (!reply) write(target.path);
  v.setUint16(offset, fields.length);
  offset += 2;
  for (const [k, value] of fields) {
    write(k);
    write(value);
  }
  return frame(
    reply ? Kind.Response : Kind.Open,
    id,
    reply ? target : pool * 256 + methods.indexOf(target.method),
    b,
    end,
  );
}

export function parseHead(f: Frame, pool: Pool) {
  const v = view(f.payload),
    credit = v.getUint32(0);
  let offset = 4;
  function short() {
    const n = v.getUint16(offset);
    offset += 2;
    return n;
  }
  function read(max: number) {
    const n = short();
    if (n > max || offset + n > v.byteLength) throw Error("Bad mux string");
    offset += n;
    return String.fromCharCode(...f.payload.subarray(offset - n, offset));
  }
  const reply = f.kind === Kind.Response;
  const path = reply ? "" : read(8192),
    method = methods[f.aux & 255];
  if (!reply && (credit > MAX_WINDOW || f.aux >> 8 !== pool || route(path, method) !== pool))
    throw Error("Bad route");
  const fields: Fields = [];
  const count = short();
  if (count > 128) throw Error("Too many headers");
  for (let i = 0; i < count; i++) fields.push([read(256), read(8192)]);
  if (
    offset !== v.byteLength ||
    !fits(fields, pool) ||
    filter(fields, pool, reply, true).length !== count
  )
    throw Error("Bad headers");
  return { fields, credit, path, method };
}
