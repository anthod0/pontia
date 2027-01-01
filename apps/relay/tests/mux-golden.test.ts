import { expect, test } from "bun:test";
import { decode, encode, frame, hello, head, Kind, word, type Frame } from "../src/mux/frame";
import { Pool } from "../src/mux/protocol";
import vectors from "../../../crates/pontia-tunnel/tests/fixtures/mux-v1.json";

const id = 0x01020304,
  nonce = Uint8Array.from([0, 1, 2, 3, 4, 5, 6, 7]);
const frames: Record<keyof typeof vectors, Frame> = {
  deviceHello: hello(true),
  edgeHello: hello(),
  goAway: frame(Kind.GoAway, 0, 1),
  ping: frame(Kind.Ping, 0, 0, nonce),
  pong: frame(Kind.Ping, 0, 0, nonce, true),
  open: head(id, Pool.E2e, 524288, [], true, { path: "/e2e/v1/requests", method: "POST" }),
  response: head(id, Pool.E2e, 0, [], false, 200),
  data: frame(Kind.Data, id, 0, Uint8Array.of(0, 255)),
  end: frame(Kind.End, id),
  reset: frame(Kind.Reset, id, 2),
  credit: frame(Kind.Credit, id, 0, word(262144)),
};
for (const name of Object.keys(vectors) as (keyof typeof vectors)[]) {
  test("Rust mux-v1 " + name, () => {
    const bytes = new Uint8Array(Buffer.from(vectors[name], "hex"));
    expect(decode(bytes)).toEqual(frames[name]);
    expect(encode(frames[name])).toEqual(bytes);
  });
}
