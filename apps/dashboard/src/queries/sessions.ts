import {
  createMutation,
  MutationObserver,
  queryOptions,
  type MutationObserverOptions,
} from "@tanstack/svelte-query";

import type {
  CreateSessionInput,
  CreateSessionResult,
  EventView,
  QueuedMessageView,
  SessionView,
  TurnView,
  UpdateSessionInput,
} from "../api/types";
import type { DeviceRuntime } from "../device/runtime";

export interface SessionConsoleDetail {
  session: SessionView;
  turns: TurnView[];
  queuedMessages: QueuedMessageView[];
  events: EventView[];
}
export type SessionResources = Partial<Record<"session" | "turns" | "queue" | "events", boolean>>;

export function createSessionQueries(device: DeviceRuntime) {
  const sessionKeys = {
    all: [device.id, "sessions"] as const,
    details: () => [...sessionKeys.all, "detail"] as const,
    detail: (sessionId: string) => [...sessionKeys.details(), sessionId] as const,
    turns: (sessionId: string) => [...sessionKeys.detail(sessionId), "turns"] as const,
    queue: (sessionId: string) => [...sessionKeys.detail(sessionId), "queue"] as const,
    optimisticChat: () => [...sessionKeys.all, "optimistic-chat"] as const,
    events: (sessionId: string) => [...sessionKeys.detail(sessionId), "events"] as const,
  };

  function sessionOptions(sessionId: string, enabled = true) {
    return queryOptions({
      queryKey: sessionKeys.detail(sessionId),
      enabled: enabled && sessionId.length > 0,
      queryFn: ({ signal }) =>
        fetchSessionSnapshot(sessionId, "session", signal, device.api.getSession),
      refetchOnMount: false,
      retryOnMount: false,
    });
  }

  function sessionTurnsOptions(sessionId: string, enabled = true) {
    return queryOptions({
      queryKey: sessionKeys.turns(sessionId),
      enabled: enabled && sessionId.length > 0,
      queryFn: ({ signal }) =>
        fetchSessionSnapshot(sessionId, "turns", signal, device.api.listTurns),
      refetchOnMount: false,
      retryOnMount: false,
    });
  }

  function sessionQueueOptions(sessionId: string, enabled = true) {
    return queryOptions({
      queryKey: sessionKeys.queue(sessionId),
      enabled: enabled && sessionId.length > 0,
      queryFn: ({ signal }) =>
        fetchSessionSnapshot(sessionId, "queue", signal, device.api.listQueue),
      refetchOnMount: false,
      retryOnMount: false,
    });
  }

  const streamedDuringSnapshot = new Map<string, EventView[]>();

  function sessionEventsOptions(sessionId: string, enabled = true) {
    return queryOptions({
      queryKey: sessionKeys.events(sessionId),
      enabled: enabled && sessionId.length > 0,
      queryFn: async ({ signal }) => {
        const streamed: EventView[] = [];
        streamedDuringSnapshot.set(sessionId, streamed);
        try {
          const events = await fetchSessionSnapshot(
            sessionId,
            "events",
            signal,
            device.api.listEvents,
          );
          const ids = new Set(events.map((event) => event.event_id));
          return events.concat(streamed.filter((event) => !ids.has(event.event_id)));
        } finally {
          if (streamedDuringSnapshot.get(sessionId) === streamed)
            streamedDuringSnapshot.delete(sessionId);
        }
      },
      refetchOnMount: false,
      retryOnMount: false,
    });
  }

  const sessionSnapshotReads = new Set<{
    sessionId: string;
    resource: keyof SessionResources;
    invalidated: boolean;
  }>();

  async function fetchSessionSnapshot<T>(
    sessionId: string,
    resource: keyof SessionResources,
    signal: AbortSignal,
    request: (sessionId: string, options: { signal: AbortSignal }) => Promise<T>,
  ): Promise<T> {
    const read = { sessionId, resource, invalidated: false };
    sessionSnapshotReads.add(read);
    try {
      while (true) {
        read.invalidated = false;
        const snapshot = await request(sessionId, { signal });
        signal.throwIfAborted();
        if (!read.invalidated) return snapshot;
      }
    } finally {
      sessionSnapshotReads.delete(read);
    }
  }

  async function refreshSessionResources(
    sessionId: string,
    resources: SessionResources,
  ): Promise<void> {
    await Promise.all([
      resources.session && device.queryClient.fetchQuery(sessionOptions(sessionId)),
      resources.turns && device.queryClient.fetchQuery(sessionTurnsOptions(sessionId)),
      resources.queue && device.queryClient.fetchQuery(sessionQueueOptions(sessionId)),
      resources.events && device.queryClient.fetchQuery(sessionEventsOptions(sessionId)),
    ]);
  }

  // A read started before a notification must not publish an older snapshot.
  function markSessionResourcesDirty(sessionId: string, resources: SessionResources): void {
    for (const read of sessionSnapshotReads) {
      if (read.sessionId === sessionId && resources[read.resource]) read.invalidated = true;
    }
  }

  function appendSessionEvent(event: EventView): void {
    const streamed = streamedDuringSnapshot.get(event.session_id);
    if (streamed && !streamed.some((item) => item.event_id === event.event_id))
      streamed.push(event);
    const key = sessionKeys.events(event.session_id);
    device.queryClient.setQueryData<EventView[]>(key, (events) => {
      if (!events || events.some((item) => item.event_id === event.event_id)) return undefined;
      return [...events, event];
    });
  }

  function clearSessionQueries(): void {
    void device.queryClient.cancelQueries({ queryKey: sessionKeys.details() });
    device.queryClient.removeQueries({ queryKey: sessionKeys.details() });
    device.queryClient.removeQueries({ queryKey: sessionKeys.optimisticChat() });
  }

  function setSessionDetail(detail: SessionConsoleDetail): void {
    const sessionId = detail.session.session_id;
    device.queryClient.setQueryData(sessionKeys.detail(sessionId), detail.session);
    device.queryClient.setQueryData(sessionKeys.turns(sessionId), detail.turns);
    device.queryClient.setQueryData(sessionKeys.queue(sessionId), detail.queuedMessages);
    device.queryClient.setQueryData(sessionKeys.events(sessionId), detail.events);
  }

  function setSessionQueue(
    sessionId: string,
    update: (messages: QueuedMessageView[]) => QueuedMessageView[],
  ): void {
    device.queryClient.setQueryData<QueuedMessageView[]>(sessionKeys.queue(sessionId), (messages) =>
      update(messages ?? []),
    );
  }

  const createSessionMutationOptions = () => ({
    mutationFn: device.api.createSession,
    onSuccess: (result: CreateSessionResult, input: CreateSessionInput) => {
      setSessionDetail({
        session: result.session,
        turns: result.initial_turn ? [result.initial_turn] : [],
        queuedMessages: [],
        events: [],
      });
      if (input.initial_task?.input) {
        device.optimisticChat.rememberOptimisticMessage(
          result.session.session_id,
          input.initial_task.input,
          result.initial_turn,
        );
      }
    },
  });

  // A delayed mutation response must never overwrite a newer streamed snapshot.
  function seedSession(session: SessionView) {
    device.queryClient.setQueryData<SessionView>(
      sessionKeys.detail(session.session_id),
      (current) => (current ? undefined : session),
    );
  }

  const updateSessionMutationOptions = () => ({
    mutationFn: ({ sessionId, input }: { sessionId: string; input: UpdateSessionInput }) =>
      device.api.updateSession(sessionId, input),
    onSuccess: seedSession,
  });

  const pinSessionMutationOptions = () => ({
    mutationFn: device.api.pinSession,
    onSuccess: seedSession,
  });

  const unpinSessionMutationOptions = () => ({
    mutationFn: device.api.unpinSession,
    onSuccess: seedSession,
  });

  const archiveSessionMutationOptions = () => ({
    mutationFn: device.api.archiveSession,
    onSuccess: seedSession,
  });

  const unarchiveSessionMutationOptions = () => ({
    mutationFn: device.api.unarchiveSession,
    onSuccess: seedSession,
  });

  const interruptSessionMutationOptions = () => ({
    mutationFn: device.api.interruptSession,
  });

  const resumeSessionMutationOptions = () => ({
    mutationFn: device.api.resumeSession,
  });

  const terminateSessionMutationOptions = () => ({
    mutationFn: device.api.terminateSession,
  });

  function createCreateSessionMutation() {
    return createMutation(createSessionMutationOptions, () => device.queryClient);
  }

  function createUpdateSessionMutation() {
    return createMutation(updateSessionMutationOptions, () => device.queryClient);
  }

  function createPinSessionMutation() {
    return createMutation(pinSessionMutationOptions, () => device.queryClient);
  }

  function createUnpinSessionMutation() {
    return createMutation(unpinSessionMutationOptions, () => device.queryClient);
  }

  function createArchiveSessionMutation() {
    return createMutation(archiveSessionMutationOptions, () => device.queryClient);
  }

  function createInterruptSessionMutation() {
    return createMutation(interruptSessionMutationOptions, () => device.queryClient);
  }

  function createResumeSessionMutation() {
    return createMutation(resumeSessionMutationOptions, () => device.queryClient);
  }

  function createTerminateSessionMutation() {
    return createMutation(terminateSessionMutationOptions, () => device.queryClient);
  }

  async function executeMutation<TData, TVariables>(
    options: MutationObserverOptions<TData, Error, TVariables>,
    variables: TVariables,
  ): Promise<TData> {
    const observer = new MutationObserver(device.queryClient, options);
    try {
      return await observer.mutate(variables);
    } finally {
      observer.reset();
    }
  }

  function mutateCreateSession(input: CreateSessionInput): Promise<CreateSessionResult> {
    return executeMutation(createSessionMutationOptions(), input);
  }

  function mutateUpdateSession(sessionId: string, input: UpdateSessionInput): Promise<SessionView> {
    return executeMutation(updateSessionMutationOptions(), { sessionId, input });
  }

  function mutatePinSession(sessionId: string): Promise<SessionView> {
    return executeMutation(pinSessionMutationOptions(), sessionId);
  }

  function mutateUnpinSession(sessionId: string): Promise<SessionView> {
    return executeMutation(unpinSessionMutationOptions(), sessionId);
  }

  function mutateArchiveSession(sessionId: string): Promise<SessionView> {
    return executeMutation(archiveSessionMutationOptions(), sessionId);
  }

  function mutateUnarchiveSession(sessionId: string): Promise<SessionView> {
    return executeMutation(unarchiveSessionMutationOptions(), sessionId);
  }

  async function mutateInterruptSession(sessionId: string): Promise<void> {
    await executeMutation(interruptSessionMutationOptions(), sessionId);
  }

  async function mutateResumeSession(sessionId: string): Promise<void> {
    await executeMutation(resumeSessionMutationOptions(), sessionId);
  }

  async function mutateTerminateSession(sessionId: string): Promise<void> {
    await executeMutation(terminateSessionMutationOptions(), sessionId);
  }
  return {
    sessionKeys,
    sessionOptions,
    sessionTurnsOptions,
    sessionQueueOptions,
    sessionEventsOptions,
    refreshSessionResources,
    markSessionResourcesDirty,
    appendSessionEvent,
    clearSessionQueries,
    setSessionDetail,
    setSessionQueue,
    createCreateSessionMutation,
    createUpdateSessionMutation,
    createPinSessionMutation,
    createUnpinSessionMutation,
    createArchiveSessionMutation,
    createInterruptSessionMutation,
    createResumeSessionMutation,
    createTerminateSessionMutation,
    mutateCreateSession,
    mutateUpdateSession,
    mutatePinSession,
    mutateUnpinSession,
    mutateArchiveSession,
    mutateUnarchiveSession,
    mutateInterruptSession,
    mutateResumeSession,
    mutateTerminateSession,
  };
}
