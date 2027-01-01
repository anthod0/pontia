import { DurableObject } from "cloudflare:workers";
import { Stream, type Attachment } from "./stream";
import {
  decode,
  encode,
  frame,
  head,
  hello,
  Kind,
  limits,
  MAX,
  Reset,
  type Frame,
} from "../mux/frame";
import { filter, Pool, protocol, route } from "../mux/protocol";
import { lateCancel, Ledger, Streams, Writer } from "../mux/flow";

type Device = {
  role: "device";
  connId: string;
  generation: number;
  deadline: number;
  state: "pending" | "draining" | "active";
  limits?: ReturnType<typeof limits>;
};

function metadata(ws: WebSocket): Device {
  return ws.deserializeAttachment();
}

function send(ws: WebSocket, f: Frame) {
  if (ws.readyState === 1) ws.send(encode(f));
}

function error(status: number) {
  return new Response(null, { status });
}

export class DeviceTunnelDO extends DurableObject<unknown> {
  private streams = new Streams<Stream>();
  private writer = new Writer();
  private active?: WebSocket;
  private generation = 0;
  private lastActivity = 0;
  private probe?: { nonce: Uint8Array; timer: ReturnType<typeof setTimeout> };
  constructor(ctx: DurableObjectState, env: unknown) {
    super(ctx, env);
    for (const ws of ctx.getWebSockets("device")) {
      const d = metadata(ws);
      this.generation = Math.max(this.generation, d.generation);
      if (d.state === "active" && ws.readyState === 1) this.active = ws;
    }
    for (const ws of ctx.getWebSockets("preview_ws")) {
      const { id, ledger, connId, port } = ws.deserializeAttachment() as Attachment;
      if (!this.active || metadata(this.active).connId !== connId) {
        ws.close(1001);
        continue;
      }
      const saved = Object.assign(new Ledger(ledger.tx, ledger.initial), ledger);
      this.create(this.active, id, Pool.PreviewWs, saved, port).browser = ws;
    }
  }

  private create(ws: WebSocket, id: number, pool: Pool, ledger: Ledger, port: number) {
    const d = metadata(ws);
    const s = new Stream(
      id,
      pool,
      ledger,
      ws,
      d.connId,
      d.limits!.payload,
      port,
      this.writer,
      this.ctx,
      () => {
        this.streams.active.delete(id);
        if (metadata(ws).state === "draining" && !this.busy(ws) && ws.readyState === 1)
          ws.close(1000);
      },
    );
    this.streams.active.set(id, s);
    return s;
  }

  private busy(ws: WebSocket) {
    return [...this.streams.active.values()].some((s) => s.device === ws);
  }

  private schedule() {
    const deadlines = this.ctx
      .getWebSockets("device")
      .filter((ws) => ws.readyState === 1)
      .map((ws) => metadata(ws).deadline)
      .filter(Boolean);
    if (deadlines.length) return this.ctx.storage.setAlarm(Math.min(...deadlines));
    return this.ctx.storage.deleteAlarm();
  }

  async alarm() {
    for (const ws of this.ctx.getWebSockets("device")) {
      const { deadline } = metadata(ws);
      if (deadline && deadline <= Date.now()) this.disconnect(ws, 1001);
    }
    await this.schedule();
  }

  private clearProbe() {
    clearTimeout(this.probe?.timer);
    this.probe = undefined;
  }

  private ping(ws: WebSocket) {
    if (this.probe || Date.now() - this.lastActivity < 15000) return;
    const nonce = crypto.getRandomValues(new Uint8Array(8));
    this.probe = { nonce, timer: setTimeout(() => this.disconnect(ws, 1001), 5000) };
    send(ws, frame(Kind.Ping, 0, 0, nonce));
  }

  async fetch(req: Request) {
    const url = new URL(req.url);
    if (url.pathname === "/tunnel") {
      const pair = new WebSocketPair();
      this.ctx.acceptWebSocket(pair[1], ["device"]);
      pair[1].serializeAttachment({
        role: "device",
        state: "pending",
        connId: crypto.randomUUID(),
        generation: 0,
        deadline: Date.now() + 5000,
      } satisfies Device);
      await this.schedule();
      return new Response(null, {
        status: 101,
        webSocket: pair[0],
        headers: { "sec-websocket-protocol": protocol },
      });
    }
    const ws = this.active;
    if (!ws || ws.readyState !== 1) return error(503);
    const path = url.pathname + url.search;
    const method = path.startsWith("/preview/v1/ws/") ? "POST" : req.method;
    const pool = route(path, method);
    if (!pool) return error(400);
    const caps = metadata(ws).limits!;
    const slot = this.streams.allocate(pool, caps.streams);
    if (!slot) return error(pool === Pool.Webhook ? 429 : 503);
    const fields = filter(
      [...req.headers].filter(([k]) => k !== "host"),
      pool,
      false,
      true,
    );
    let open;
    try {
      open = head(slot.id, pool, slot.credit, fields, !req.body && pool !== Pool.PreviewWs, {
        path,
        method,
      });
    } catch {
      return error(400);
    }
    if (open.payload.length > caps.payload) return error(400);
    this.ping(ws);
    const s = this.create(
      ws,
      slot.id,
      pool,
      new Ledger(caps.credit, slot.credit),
      pool === Pool.PreviewWs ? Number(path.split("/")[4]) : 0,
    );
    return s.start(req, open);
  }

  private drain(ws: WebSocket) {
    const d = metadata(ws);
    if (d.state !== "active") return;
    this.active = undefined;
    this.clearProbe();
    ws.serializeAttachment({ ...d, state: "draining", deadline: Date.now() + 5000 });
    for (const s of this.streams.active.values())
      if (s.device === ws && s.pool === Pool.PreviewWs) s.stop(503, Reset.Cancel);
    if (!this.busy(ws) && ws.readyState === 1) ws.close(1000);
  }

  private disconnect(ws: WebSocket, code: number) {
    if (ws === this.active) {
      this.active = undefined;
      this.clearProbe();
    }
    for (const s of this.streams.active.values()) if (s.device === ws) s.stop(503);
    if (ws.readyState === 1) ws.close(code);
  }

  async webSocketMessage(ws: WebSocket, msg: string | ArrayBuffer) {
    const info = ws.deserializeAttachment() as Device | Attachment;
    if (info.role === "preview_ws") {
      const s = this.streams.active.get(info.id);
      if (s?.browser === ws) s.upstream(msg);
      return;
    }
    if (typeof msg === "string") return this.disconnect(ws, 1002);
    if (msg.byteLength > MAX) return this.disconnect(ws, 1009);
    const f = decode(new Uint8Array(msg));
    if (info.state === "pending") {
      const caps = typeof f === "number" ? undefined : limits(f);
      if (!caps || info.deadline <= Date.now()) return this.disconnect(ws, 1002);
      if (this.active) {
        send(this.active, frame(Kind.GoAway, 0, 1));
        this.drain(this.active);
      }
      send(ws, hello());
      ws.serializeAttachment({
        ...info,
        limits: caps,
        generation: ++this.generation,
        state: "active",
        deadline: 0,
      });
      this.active = ws;
      this.lastActivity = Date.now();
      await this.schedule();
      return;
    }
    if (ws === this.active) this.lastActivity = Date.now();
    if (f === 0) return this.disconnect(ws, 1002);
    const id = typeof f === "number" ? f : f.id;
    const s = this.streams.active.get(id);
    if (typeof f === "number" || f.kind === Kind.Open) {
      if (s?.device === ws) s.stop(502, Reset.Protocol);
      else send(ws, frame(Kind.Reset, id, Reset.Protocol));
      return;
    }
    if (f.kind === Kind.Hello) return this.disconnect(ws, 1002);
    if (f.kind === Kind.GoAway) {
      this.drain(ws);
      await this.schedule();
      return;
    }
    if (f.kind === Kind.Ping) {
      if (!f.flag) send(ws, { ...f, flag: true });
      else if (ws === this.active && this.probe?.nonce.every((n, i) => n === f.payload[i]))
        this.clearProbe();
      return;
    }
    if (s?.device === ws) s.input(f);
    else if (lateCancel(f)) send(ws, frame(Kind.Reset, id, Reset.Cancel));
  }

  webSocketClose(ws: WebSocket, code: number, reason: string) {
    const info = ws.deserializeAttachment() as Device | Attachment;
    if (info.role === "device") this.disconnect(ws, 1001);
    else {
      const s = this.streams.active.get(info.id);
      if (s?.browser === ws) s.closeBrowser(code, reason);
    }
  }

  webSocketError(ws: WebSocket) {
    this.webSocketClose(ws, 1011, "");
  }
}
