import type { Translator } from "$lib/i18n";
import type {
  WorkflowDetailView,
  WorkflowListItemView,
  WorkflowNodeStatus,
  WorkflowNodeView,
  WorkflowState,
} from "../../api/types";

export const activeWorkflowStates = new Set<WorkflowState>([
  "pending",
  "running",
  "paused",
  "blocked",
]);

export const cancellableWorkflowStates = new Set<WorkflowState>([
  "pending",
  "running",
  "paused",
  "blocked",
]);

export function activeWorkflowCount(
  workflows: readonly Pick<WorkflowListItemView, "state">[] | undefined,
): number {
  return workflows?.filter((workflow) => activeWorkflowStates.has(workflow.state)).length ?? 0;
}

export function workflowGroups(items: WorkflowListItemView[]): {
  active: WorkflowListItemView[];
  finished: WorkflowListItemView[];
} {
  const active = items.filter((item) => activeWorkflowStates.has(item.state));
  const finished = items.filter((item) => !activeWorkflowStates.has(item.state));
  active.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  finished.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  return { active, finished };
}

export interface WorkflowStage<T> {
  number: number;
  nodes: T[];
}

function dependencyNode<T>(byId: Map<string, T>, dependencyId: string): T {
  const dependency = byId.get(dependencyId);
  if (!dependency) throw new Error(`Workflow dependency not found: ${dependencyId}`);
  return dependency;
}

export function workflowStages<T extends Pick<WorkflowNodeView, "id" | "depends_on">>(
  nodes: T[],
): WorkflowStage<T>[] {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const depths = new Map<string, number>();
  const depth = (node: T): number => {
    const known = depths.get(node.id);
    if (known !== undefined) return known;
    const dependencies = node.depends_on.map((id) => dependencyNode(byId, id));
    const value = dependencies.length ? Math.max(...dependencies.map(depth)) + 1 : 0;
    depths.set(node.id, value);
    return value;
  };
  const groups: T[][] = [];
  for (const node of nodes) (groups[depth(node)] ??= []).push(node);
  return groups
    .filter(Boolean)
    .map((stageNodes, index) => ({ number: index + 1, nodes: stageNodes }));
}

export function activeNode(status: WorkflowNodeStatus): boolean {
  return status === "starting" || status === "running" || status === "waiting_for_interaction";
}

export function waitingOn(
  node: WorkflowNodeView,
  workflow: WorkflowDetailView,
): WorkflowNodeView[] {
  const byId = new Map(workflow.nodes.map((candidate) => [candidate.id, candidate]));
  return node.depends_on
    .map((id) => dependencyNode(byId, id))
    .filter((dependency) => dependency.status !== "completed");
}

export function triggeringNode(workflow: WorkflowDetailView): WorkflowNodeView | undefined {
  const status =
    workflow.state === "blocked" ? "blocked" : workflow.state === "failed" ? "failed" : null;
  return status ? workflow.nodes.find((node) => node.status === status) : undefined;
}

export function elapsedLabel(elapsedMs: number): string {
  const minutes = Math.max(0, Math.round(elapsedMs / 60_000));
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const remainder = minutes % 60;
  return remainder ? `${hours}h ${remainder}m` : `${hours}h`;
}

export function workflowTone(state: WorkflowState): string {
  if (state === "running") return "text-busy";
  if (state === "blocked") return "text-interrupted";
  if (state === "failed") return "text-destructive";
  if (state === "completed") return "text-success";
  return "text-inactive";
}
export function workflowTimeAgo(value: string, t: Translator, now = Date.now()): string {
  const minutes = Math.max(0, Math.round((now - new Date(value).getTime()) / 60_000));
  if (minutes < 60) return t("workflows.minutesAgo", { count: minutes });
  const hours = Math.round(minutes / 60);
  if (hours < 24) return t("workflows.hoursAgo", { count: hours });
  return t("workflows.daysAgo", { count: Math.round(hours / 24) });
}
