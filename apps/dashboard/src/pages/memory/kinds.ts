import type { MessageKey } from "$lib/i18n";
import type { MemoryKind } from "../../api/types";

const labels: Record<MemoryKind, MessageKey> = {
  user: "memory.kind.user",
  fact: "memory.kind.fact",
  lesson: "memory.kind.lesson",
};

export function memoryKindLabel(kind: MemoryKind): MessageKey {
  return labels[kind];
}

export const memoryKinds = Object.keys(labels) as MemoryKind[];
