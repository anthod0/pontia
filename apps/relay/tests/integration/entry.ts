import { DurableObject } from "cloudflare:workers";
import app, { DeviceTunnelDO as Tunnel } from "../../src";
import type { Env } from "../../src/env";

// Reconstruct the application instance while retaining workerd's real sockets
// and attachments, without waiting for its idle eviction heuristic.

export class DeviceTunnelDO extends DurableObject<Env> {
  private tunnel = new Tunnel(this.ctx, this.env);
  fetch(req: Request) {
    if (new URL(req.url).pathname === "/rebuild") {
      this.tunnel = new Tunnel(this.ctx, this.env);
      return Response.json({
        preview: this.ctx.getWebSockets("preview_ws").map((ws) => ws.deserializeAttachment()),
        devices: this.ctx
          .getWebSockets("device")
          .filter((ws) => ws.readyState === 1)
          .map((ws) => ws.deserializeAttachment().state),
      });
    }
    if (new URL(req.url).pathname.endsWith("/stall"))
      return this.tunnel.fetch(req).then((r) => new Response(null, { status: r.status }));
    return this.tunnel.fetch(req);
  }

  alarm() {
    return this.tunnel.alarm();
  }

  webSocketMessage(ws: WebSocket, msg: ArrayBuffer | string) {
    return this.tunnel.webSocketMessage(ws, msg);
  }

  webSocketClose(ws: WebSocket, code: number, reason: string) {
    this.tunnel.webSocketClose(ws, code, reason);
  }

  webSocketError(ws: WebSocket) {
    this.tunnel.webSocketError(ws);
  }
}

export default {
  async fetch(req: Request, env: Env) {
    const url = new URL(req.url);
    const id = req.headers.get("x-test-rebuild");
    if (id)
      return env.DEVICE_TUNNEL.get(env.DEVICE_TUNNEL.idFromName(id)).fetch(
        "https://do.internal/rebuild",
      );
    // Bun's Miniflare transport substitutes the loopback listener as Host.
    const host = req.headers.get("x-test-host") ?? env.CONTROL_HOSTNAME;
    const headers = new Headers(req.headers);
    headers.set("host", host);
    headers.delete("x-test-host");
    let touched = false;
    const bindings = {
      ...env,
      get DEVICE_TUNNEL() {
        touched = true;
        return env.DEVICE_TUNNEL;
      },
    };
    const res = await app.fetch(
      new Request("https://" + host + url.pathname + url.search, {
        method: req.method,
        body: req.body,
        headers,
        signal: req.signal,
      }),
      bindings,
    );
    res.headers.set("x-test-do", String(touched));
    return res;
  },
};
