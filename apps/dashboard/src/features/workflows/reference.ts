import type { WorkflowListItemView } from "../../api/types";
import { escapeXml } from "$lib/uploads/message";

type WorkflowReference = Pick<WorkflowListItemView, "workflow_id" | "title">;

export function workflowReference(workflow: WorkflowReference): string {
  return `<workflow workflow_id="${escapeXml(workflow.workflow_id)}">${escapeXml(workflow.title)}</workflow>`;
}

export function withWorkflowReference(draft: string, workflow: WorkflowReference): string {
  return `${workflowReference(workflow)}\n${draft}`;
}
