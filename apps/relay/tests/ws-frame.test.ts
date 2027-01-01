import { expect, test } from "bun:test";
import { WsDecoder, wsFrame, closeFrame, maxMessage } from "../src/mux/ws-frame";
import { word } from "../src/mux/frame";

test("fragmented header, payload, coalesced controls and close", () => {
  const wire = new Uint8Array([
    ...wsFrame(1, new TextEncoder().encode("更新")),
    ...wsFrame(3, Uint8Array.of(1)),
    ...wsFrame(4, new Uint8Array()),
    ...closeFrame(1000, "ok"),
  ]);
  for (let i = 0; i <= wire.length; i++) {
    const d = new WsDecoder();
    const messages = [...d.push(wire.subarray(0, i)), ...d.push(wire.subarray(i))];
    expect(messages.map((m) => m.kind)).toEqual([1, 3, 4, 5]);
    expect(messages[0].data).toBe("更新");
    expect(messages[3]).toMatchObject({ code: 1000, data: "ok" });
    expect(d.pending).toBeFalse();
  }
});

test("rejects oversize on header alone and validates controls and UTF-8", () => {
  for (const [kind, n] of [
    [2, maxMessage + 1],
    [1, 0xffffffff],
    [3, 126],
    [5, 1],
    [6, 0],
  ]) {
    expect(() => [...new WsDecoder().push(Uint8Array.of(kind, ...word(n)))]).toThrow();
  }

  expect(() => [...new WsDecoder(1).push(Uint8Array.of(2, ...word(2)))]).toThrow(RangeError);
  for (const code of [999, 1004, 1005, 1006, 1015, 2000, 5000])
    expect(() => closeFrame(code)).toThrow();
  expect(() => wsFrame(1, Uint8Array.of(255))).toThrow();
  expect(() => [...new WsDecoder().push(Uint8Array.of(5, 0, 0, 0, 3, 3, 232, 255))]).toThrow();
});
