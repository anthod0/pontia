import { type Ledger, type Writer, chunkSize, KiB, MiB } from "../mux/flow";
import { encode, frame, Kind, parseHead, Reset, view, word, type Frame } from "../mux/frame";
import { Pool } from "../mux/protocol";
import { closeFrame, maxMessage, WsDecoder, wsFrame } from "../mux/ws-frame";

export interface Attachment {
  role: "preview_ws";
  id: number;
  connId: string;
  port: number;
  ledger: Pick<Ledger, "tx" | "rx" | "initial" | "consumed">;
}
type Timer = ReturnType<typeof setTimeout>;

export class Stream {
  private reply?: (r: Response) => void;
  private timeout?: Timer;
  private reader?: Pick<ReadableStreamDefaultReader<Uint8Array>, "read" | "cancel">;
  private reading = false;
  private uploaded = 0;
  private sentEnd = false;
  private receivedEnd = false;
  private pending: Uint8Array[] = [];
  private queued = 0;
  private controller?: ReadableStreamDefaultController<Uint8Array>;
  private waiting?: () => void;
  private chunks: Uint8Array[] = [];
  private decoder = new WsDecoder();
  private partialTimeout?: Timer;
  private stopped = false;
  private protocols: string[] = [];
  private noBody = false;
  browser?: WebSocket;
  constructor(
    readonly id: number,
    readonly pool: Pool,
    readonly ledger: Ledger,
    readonly device: WebSocket,
    private connId: string,
    private maxPayload: number,
    private port: number,
    private writer: Writer,
    private ctx: DurableObjectState,
    private remove: () => void,
  ) {}

  private send(f: Frame) {
    if (this.device.readyState === 1) this.device.send(encode(f));
  }

  private arm() {
    if (this.reply)
      this.timeout = setTimeout(
        () => this.stop(504, Reset.Cancel),
        this.pool === Pool.PreviewWs ? 15000 : this.pool === Pool.PreviewHttp ? 60000 : 30000,
      );
  }

  start(req: Request, open: Frame) {
    this.noBody = req.method === "HEAD";
    this.protocols =
      req.headers
        .get("sec-websocket-protocol")
        ?.split(",")
        .map((x) => x.trim()) ?? [];
    const response = new Promise<Response>((resolve) => {
      this.reply = resolve;
    });
    this.send(open);
    this.sentEnd = open.flag;
    if (req.body && !open.flag && this.pool !== Pool.PreviewWs) {
      this.reader = req.body.getReader();
      this.write();
    } else this.arm();
    req.signal.addEventListener("abort", () => this.stop(499, Reset.Cancel), { once: true });
    return response;
  }

  private async read() {
    this.reading = true;
    try {
      const { done, value } = await this.reader!.read();
      if (this.stopped) return;
      if (done) {
        this.sentEnd = true;
        this.send(frame(Kind.End, this.id));
        this.arm();
        this.finish();
        return;
      }
      this.uploaded += value.length;
      if (this.pool <= Pool.Webhook && this.uploaded > 2 * MiB)
        return this.stop(413, Reset.TooLarge);
      if (value.length) this.pending.push(value);
      this.reading = false;
      this.write();
    } catch {
      this.stop(400, Reset.Cancel);
    }
  }

  private write() {
    if (this.stopped || this.reading || !this.ledger.tx || this.sentEnd) return;
    if (!this.pending.length) {
      if (this.reader) void this.read();
      return;
    }
    this.writer.enqueue(this.id, () => {
      if (this.stopped) return;
      const b = this.pending[0];
      const n = chunkSize(b.length, this.ledger.tx, this.maxPayload);
      this.send(frame(Kind.Data, this.id, 0, b.subarray(0, n)));
      this.ledger.tx -= n;
      if (this.browser) this.queued -= n;
      if (n === b.length) this.pending.shift();
      else this.pending[0] = b.subarray(n);
      this.checkpoint();
      this.write();
    });
  }

  private consumed(bytes: number) {
    if (this.receivedEnd) return;
    const grant = this.ledger.consume(bytes);
    if (grant) this.send(frame(Kind.Credit, this.id, 0, word(grant)));
  }

  private body() {
    const highWaterMark = 64 * KiB;
    let buffered = 0;
    // Enqueuing can satisfy a pending read or just fill the local queue.
    // Return credit only for bytes that actually left that queue.
    const account = (c: ReadableStreamDefaultController<Uint8Array>) => {
      const queued = highWaterMark - (c.desiredSize ?? highWaterMark);
      this.consumed(buffered - queued);
      buffered = queued;
    };
    return new ReadableStream<Uint8Array>(
      {
        start: (c) => {
          this.controller = c;
        },
        pull: async (c) => {
          account(c);
          if (!this.chunks.length && !this.receivedEnd)
            await new Promise<void>((resolve) => {
              this.waiting = resolve;
            });
          if (this.stopped) return;
          const b = this.chunks.shift();
          if (b) {
            c.enqueue(b);
            buffered += b.length;
            account(c);
          }
          this.finish();
        },
        cancel: () => {
          this.controller = undefined;
          this.stop(499, Reset.Cancel);
        },
      },
      new ByteLengthQueuingStrategy({ highWaterMark }),
    );
  }

  private finish() {
    if (!this.receivedEnd || this.chunks.length || this.stopped) return;
    this.controller?.close();
    this.controller = undefined;
    if (this.sentEnd) this.stop(200);
  }

  private respond(f: Frame) {
    if (!this.reply) throw Error("Duplicate response");
    const { fields, credit } = parseHead(f, this.pool);
    if (credit && !this.ledger.grant(credit)) return this.stop(502, Reset.Flow);
    clearTimeout(this.timeout);
    const headers = new Headers(fields);
    this.receivedEnd = f.flag;
    if (this.pool === Pool.PreviewWs && f.aux === 200) {
      const selected = headers.get("sec-websocket-protocol");
      if (f.flag || (selected !== null && (!selected || !this.protocols.includes(selected))))
        throw Error("Invalid WS response");
      const pair = new WebSocketPair();
      this.ctx.acceptWebSocket(pair[1], ["preview_ws", "s:" + this.id]);
      this.browser = pair[1];
      this.checkpoint();
      this.reply(
        new Response(null, {
          status: 101,
          webSocket: pair[0],
          headers: selected ? { "sec-websocket-protocol": selected } : {},
        }),
      );
    } else {
      if (this.pool === Pool.PreviewWs) {
        this.send(frame(Kind.End, this.id));
        this.sentEnd = true;
      }
      this.noBody ||= [204, 205, 304].includes(f.aux);
      this.reply(
        new Response(f.flag || this.noBody ? null : this.body(), { status: f.aux, headers }),
      );
    }
    this.reply = undefined;
    this.finish();
    this.write();
  }

  input(f: Frame) {
    try {
      if (f.kind === Kind.Reset) {
        switch (f.aux) {
          case Reset.Idle:
            return this.stop(504);
          case Reset.Shutdown:
            return this.stop(503);
          case Reset.TooLarge:
            return this.stop(413);
          case Reset.Overloaded:
            return this.stop(this.pool === Pool.Webhook ? 429 : 503);
          default:
            return this.stop(502);
        }
      }
      if (f.kind === Kind.Credit) {
        if (!this.ledger.grant(view(f.payload).getUint32(0))) return this.stop(502, Reset.Flow);
        this.checkpoint();
        this.write();
        return;
      }
      if (f.kind === Kind.Response) return this.respond(f);
      if (this.reply || this.receivedEnd || (f.kind !== Kind.Data && f.kind !== Kind.End))
        return this.stop(502, Reset.Protocol);
      if (!this.ledger.receive(f.payload.length)) return this.stop(502, Reset.Flow);
      this.receivedEnd = f.flag || f.kind === Kind.End;
      if (this.browser) return this.downstream(f.payload);
      if (f.payload.length) {
        if (this.noBody) return this.stop(502, Reset.Protocol);
        this.chunks.push(f.payload);
      }
      this.waiting?.();
      this.waiting = undefined;
      this.finish();
    } catch {
      this.stop(502, Reset.Protocol, 1002);
    }
  }

  private downstream(b: Uint8Array) {
    try {
      for (const msg of this.decoder.push(b)) {
        if (msg.kind <= 2) this.browser!.send(msg.data);
        if (msg.kind === 5) {
          this.browser!.close(msg.code ?? 1000, typeof msg.data === "string" ? msg.data : "");
          return this.stop(200, Reset.Cancel);
        }
      }
    } catch (e) {
      if (e instanceof RangeError) return this.closeBrowser(1009);
      return this.stop(502, Reset.Protocol, 1002);
    }
    if (this.receivedEnd)
      return this.decoder.pending
        ? this.stop(502, Reset.Protocol, 1002)
        : this.stop(200, Reset.Cancel, 1000);
    this.consumed(b.length);
    this.checkpoint();
  }

  upstream(msg: string | ArrayBuffer) {
    const b = typeof msg === "string" ? new TextEncoder().encode(msg) : new Uint8Array(msg);
    if (b.length > maxMessage) return this.closeBrowser(1009);
    if (this.queued + b.length + 5 - this.ledger.tx > MiB) return this.stop(502, Reset.Flow, 1008);
    this.pending.push(wsFrame(typeof msg === "string" ? 1 : 2, b));
    this.queued += b.length + 5;
    this.checkpoint();
    this.write();
  }

  closeBrowser(code: number, reason = "") {
    let data;
    try {
      data = closeFrame(code, reason);
    } catch {
      data = wsFrame(5, new Uint8Array());
    }
    if (!this.queued && this.ledger.tx >= data.length)
      this.send(frame(Kind.Data, this.id, 0, data, true));
    this.stop(200, Reset.Cancel, code);
  }

  private checkpoint() {
    if (!this.browser) return;
    // Partial messages cannot fit in attachments. Keep the instance awake until
    // both directions reach a frame boundary, bounding stalled fragments.
    if (this.queued || this.decoder.pending) {
      this.partialTimeout ??= setTimeout(() => this.stop(504, Reset.Idle, 1008), 60000);
      return;
    }
    clearTimeout(this.partialTimeout);
    this.partialTimeout = undefined;
    this.browser.serializeAttachment({
      role: "preview_ws",
      id: this.id,
      connId: this.connId,
      port: this.port,
      ledger: { ...this.ledger },
    } satisfies Attachment);
  }

  stop(status: number, reset?: Reset, code = 1001) {
    if (this.stopped) return;
    this.stopped = true;
    clearTimeout(this.partialTimeout);
    clearTimeout(this.timeout);
    if (reset !== undefined) this.send(frame(Kind.Reset, this.id, reset));
    this.remove();
    this.reply?.(new Response(null, { status }));
    if (status === 499) {
      if (this.controller?.desiredSize != null) this.controller.close();
    } else this.controller?.error(Error("Device stream closed"));
    this.waiting?.();
    if (this.reader && !this.sentEnd) void this.reader.cancel().catch(() => {});
    if (this.browser?.readyState === 1) this.browser.close(code);
  }
}
