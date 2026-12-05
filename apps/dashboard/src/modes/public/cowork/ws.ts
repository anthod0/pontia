import { type WsClientFrame, WS_MEMBERSHIP_REVOKED } from "@pontia/cowork-contract/ws";
import type { WsServerEvent, TeamWsHandlers } from "../../../features/cowork/types";
import { refreshCoworkSession } from "./client";

const delays = [1000, 2000, 5000, 15000, 30000];

export function connectTeamWs(teamId: string, handlers: TeamWsHandlers) {
  let stopped = false;
  let refreshed = false;
  let attempt = 0;
  let retry: ReturnType<typeof setTimeout>;
  let heartbeat: ReturnType<typeof setInterval>;
  let pongTimeout: ReturnType<typeof setTimeout>;
  let socket: WebSocket;

  function reconnect() {
    if (stopped) return;
    retry = setTimeout(connect, delays[Math.min(attempt++, delays.length - 1)]);
  }

  function connect() {
    if (stopped) return;
    let opened = false;
    // oxlint-disable-next-line no-restricted-globals -- Cowork sockets connect directly to the Cloud API.
    socket = new WebSocket(`wss://pontia.dev/api/cowork/teams/${encodeURIComponent(teamId)}/ws`);
    socket.onopen = () => {
      if (stopped) return;
      opened = true;
      refreshed = false;
      attempt = 0;
      heartbeat = setInterval(() => {
        if (socket.readyState !== socket.OPEN) return;
        socket.send(JSON.stringify({ type: "ping" } satisfies WsClientFrame));
        pongTimeout = setTimeout(() => socket.close(), 10000);
      }, 30000);
      handlers.onOpen?.();
    };
    socket.onmessage = ({ data }) => {
      if (stopped) return;
      const event: WsServerEvent | { type: "pong" } = JSON.parse(data);
      if (event.type === "pong") clearTimeout(pongTimeout);
      else handlers.onEvent(event);
    };
    socket.onclose = (event) => {
      clearInterval(heartbeat);
      clearTimeout(pongTimeout);
      handlers.onClose?.(event);
      if (stopped) return;
      if (event.code === WS_MEMBERSHIP_REVOKED) {
        stopped = true;
        handlers.onMembershipRevoked?.();
      } else if (!opened && !refreshed && event.code !== 1000) {
        refreshed = true;
        void refreshCoworkSession().then(connect, reconnect);
      } else {
        reconnect();
      }
    };
  }

  connect();
  return {
    close() {
      stopped = true;
      clearTimeout(retry);
      clearInterval(heartbeat);
      clearTimeout(pongTimeout);
      socket.close();
    },
  };
}
