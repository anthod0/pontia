import { PersistedState, scopedKey } from "$lib/storage";
import type { WorkflowReference } from "./reference";

const drafts = new Map<string, WorkflowReferenceDraft>();

function parseReferences(saved: string): WorkflowReference[] | undefined {
  const value: unknown = JSON.parse(saved);
  if (
    !Array.isArray(value) ||
    value.some(
      (item) =>
        typeof item !== "object" ||
        item === null ||
        typeof (item as WorkflowReference).workflow_id !== "string" ||
        typeof (item as WorkflowReference).title !== "string",
    )
  )
    return undefined;
  return value as WorkflowReference[];
}

class WorkflowReferenceDraft {
  readonly #state: PersistedState<WorkflowReference[]>;
  pulse = $state<{ workflowId: string; version: number } | null>(null);

  constructor(key: string) {
    this.#state = new PersistedState(key, [], {
      parse: parseReferences,
      stringify: (references) => (references.length ? JSON.stringify(references) : null),
    });
  }

  get references(): WorkflowReference[] {
    return this.#state.current;
  }

  add(reference: WorkflowReference): boolean {
    const index = this.references.findIndex((item) => item.workflow_id === reference.workflow_id);
    if (index < 0) {
      this.#state.current = [...this.references, reference];
      return true;
    }
    if (this.references[index]?.title !== reference.title) {
      this.#state.current = this.references.map((item, itemIndex) =>
        itemIndex === index ? reference : item,
      );
    }
    this.pulse = {
      workflowId: reference.workflow_id,
      version: (this.pulse?.version ?? 0) + 1,
    };
    return false;
  }

  remove(workflowId: string): void {
    this.#state.current = this.references.filter((item) => item.workflow_id !== workflowId);
  }

  removeLast(): boolean {
    if (!this.references.length) return false;
    this.#state.current = this.references.slice(0, -1);
    return true;
  }

  clearSent(sent: readonly WorkflowReference[]): void {
    const sentIds = new Set(sent.map((item) => item.workflow_id));
    this.#state.current = this.references.filter((item) => !sentIds.has(item.workflow_id));
  }
}

export function createWorkflowReferenceDraft(
  deviceId: string,
  draftId: string,
): WorkflowReferenceDraft {
  const key = scopedKey("pontia.workflowReferenceDraft", deviceId, draftId);
  let draft = drafts.get(key);
  if (!draft) drafts.set(key, (draft = new WorkflowReferenceDraft(key)));
  return draft;
}
