import type { WorkflowListItemView } from "../../api/types";
import { escapeXml } from "$lib/uploads/message";

export type WorkflowReference = Pick<WorkflowListItemView, "workflow_id" | "title">;

export type WorkflowReferencePart =
  | { kind: "text"; text: string }
  | { kind: "workflow"; workflow: WorkflowReference };

const workflowElementPattern = /<workflow\b[^>]*>[^]*?<\/workflow>/g;

export function workflowReference(workflow: WorkflowReference): string {
  return `<workflow workflow_id="${escapeXml(workflow.workflow_id)}">${escapeXml(workflow.title)}</workflow>`;
}

export function workflowReferenceMessage(
  workflows: readonly WorkflowReference[],
  message: string,
): string {
  return [...workflows.map(workflowReference), message].filter(Boolean).join("\n");
}

function parseWorkflowElement(value: string): WorkflowReference | null {
  const document = new DOMParser().parseFromString(value, "application/xml");
  if (document.querySelector("parsererror")) return null;
  const node = document.documentElement;
  if (
    node.tagName !== "workflow" ||
    node.attributes.length !== 1 ||
    !node.hasAttribute("workflow_id") ||
    Array.from(node.childNodes).some((child) => child.nodeType !== Node.TEXT_NODE)
  )
    return null;
  const workflow_id = node.getAttribute("workflow_id") ?? "";
  const title = node.textContent ?? "";
  return workflow_id && title ? { workflow_id, title } : null;
}

export function parseWorkflowReferences(value: string): WorkflowReferencePart[] {
  const parts: WorkflowReferencePart[] = [];
  let offset = 0;
  for (const match of value.matchAll(workflowElementPattern)) {
    const index = match.index;
    const workflow = parseWorkflowElement(match[0]);
    if (!workflow) continue;
    if (index > offset) parts.push({ kind: "text", text: value.slice(offset, index) });
    parts.push({ kind: "workflow", workflow });
    offset = index + match[0].length;
  }
  if (offset < value.length) parts.push({ kind: "text", text: value.slice(offset) });
  return parts.length ? parts : [{ kind: "text", text: value }];
}
