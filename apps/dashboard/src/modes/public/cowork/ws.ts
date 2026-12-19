import { type WsClientFrame, WS_MEMBERSHIP_REVOKED } from "@pontia/cowork-contract/ws";
import type { WsServerEvent, TeamWsHandlers } from "../../../features/cowork/types";
import { refreshCoworkSession } from "./client";

import { pageLifecycle, retryDelay } from "../../../services/pageLifecycle";

export function connectTeamWs(teamId: string, handlers: TeamWsHandlers) {
  let stopped = false;
  let refreshed = false;
  let attempt = 0;
  let retry: ReturnType<typeof setTimeout>;
  let heartbeat: ReturnType<typeof setInterval>;
  let pongTimeout: ReturnType<typeof setTimeout>;
  let active: WebSocket | undefined;

  function reconnect() {
    if (stopped) return;
    retry = setTimeout(connect, retryDelay(attempt++));
  }

  function connect() {
    if (stopped) return;
    let opened = false;
    // oxlint-disable-next-line no-restricted-globals -- Cowork sockets connect directly to the Cloud API.
    const socket = (active = new WebSocket(
      `wss://pontia.dev/api/cowork/teams/${encodeURIComponent(teamId)}/ws`,
    ));
    socket.onopen = () => {
      if (socket !== active) return;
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
      if (socket !== active) return;
      const event: WsServerEvent | { type: "pong" } = JSON.parse(data);
      if (event.type === "pong") clearTimeout(pongTimeout);
      else handlers.onEvent(event);
    };
    socket.onclose = (event) => {
      if (socket !== active) return;
      clearInterval(heartbeat);
      clearTimeout(pongTimeout);
      handlers.onClose?.(event);
      if (socket !== active) return;
      if (event.code === WS_MEMBERSHIP_REVOKED) {
        stopped = true;
        handlers.onMembershipRevoked?.();
      } else if (!opened && !refreshed && event.code !== 1000) {
        refreshed = true;
        void refreshCoworkSession().then(
          () => {
            if (socket === active) connect();
          },
          () => {
            if (socket === active) reconnect();
          },
        );
      } else {
        reconnect();
      }
    };
  }

  function stop() {
    clearTimeout(retry);
    clearInterval(heartbeat);
    clearTimeout(pongTimeout);
    const socket = active;
    active = undefined;
    socket?.close();
  }
  const unsubscribe = pageLifecycle.subscribe(() => {
    stop();
    attempt = 0;
    refreshed = false;
    if (!pageLifecycle.suspended) connect();
  });
  if (!pageLifecycle.suspended) connect();
  return {
    close() {
      stopped = true;
      unsubscribe();
      stop();
    },
  };
}
