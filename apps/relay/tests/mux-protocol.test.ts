import { test, expect } from "bun:test";
import {
  decode,
  encode,
  frame,
  head,
  hello,
  Kind,
  limits,
  parseHead,
  view,
  MAX,
} from "../src/mux/frame";
import { route, filter, fits, Pool, type Fields } from "../src/mux/protocol";

test("connection vs stream decode errors", () => {
  for (const n of [0, 7, MAX + 1]) expect(decode(new Uint8Array(n))).toBe(0);
  for (const k of [Kind.Hello, Kind.GoAway, Kind.Ping]) expect(decode(encode(frame(k, 9)))).toBe(0);
  for (const f of [
    frame(Kind.Data, 9),
    frame(Kind.Response, 9, 101, new Uint8Array(6)),
    frame(Kind.Reset, 9, 8),
    frame(Kind.Credit, 9),
    frame(Kind.End, 9, 0, undefined, true),
    frame(Kind.Data, 9, 1, Uint8Array.of(0)),
  ])
    expect(decode(encode(f))).toBe(9);
  expect(decode(encode(frame(Kind.Data, 9, 0, undefined, true)))).toMatchObject({ flag: true });
});

test("hello bounds and reserved bits", () => {
  for (const [offset, n] of [
    [0, 16383],
    [0, MAX - 7],
    [4, 262143],
    [4, 4194305],
    [8, 0],
    [8, 65537],
  ]) {
    const h = hello(true);
    view(h.payload).setUint32(offset, n);
    expect(limits(h)).toBeUndefined();
  }

  expect(limits(hello(), false)?.streams).toBe(240);
  expect(limits(hello())).toBeUndefined();
});

test("canonical paths and methods", () => {
  for (const path of [
    "/e2e/v1/sessions?",
    "/webhook/v1/00000000-0000-0000-0000-000000000000",
    "/preview/v1/http/01/",
    "/preview/v1/ws/65536/",
    "/preview/v1/http/1/a#b",
    "/preview/v1/ws/8/b?%2",
    "/preview/v1/http/8/[bad]",
  ])
    expect(route(path, "POST")).toBeUndefined();
  expect(route("/preview/v1/http/65535/a%20b?x=?", "OPTIONS")).toBe(Pool.PreviewHttp);
  expect(route("/preview/v1/ws/80/", "GET")).toBeUndefined();
});

test("header accounting, filtering, duplicate cookie round trip", () => {
  const fields: Fields = [
    ["connection", "x-ignore"],
    ["x-ignore", "bad"],
    ["cookie", "a"],
    ["x-pontia-preview-host", "fake"],
    ["cf-ray", "bad"],
    ["authorization", "ok"],
  ];
  expect(filter(fields, Pool.Webhook)).toEqual([["authorization", "ok"]]);
  expect(filter(fields, Pool.PreviewWs)).toEqual([["cookie", "a"]]);
  const many: Fields = Array(65).fill(["x", ""]);
  expect(fits(many, Pool.Webhook)).toBeFalse();
  expect(fits(many, Pool.E2e)).toBeTrue();
  expect(fits(Array(4).fill(["x", "v".repeat(8159)]), Pool.PreviewHttp)).toBeTrue();
  expect(fits(Array(4).fill(["x", "v".repeat(8160)]), Pool.PreviewHttp)).toBeFalse();
  expect(fits([["x", "v".repeat(8193)]], Pool.PreviewHttp)).toBeFalse();
  const cookies: Fields = [
    ["set-cookie", "a=1"],
    ["set-cookie", "b=2"],
  ];
  const f = head(1, Pool.PreviewHttp, 0, cookies, false, 200);
  expect(parseHead(f, Pool.PreviewHttp).fields).toEqual(cookies);
  expect(() => parseHead(f, Pool.Webhook)).toThrow();
  f.payload = f.payload.slice(0, -1);
  expect(() => parseHead(f, Pool.PreviewHttp)).toThrow();
});
