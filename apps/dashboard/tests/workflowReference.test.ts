import { describe, expect, test } from "vitest";
import {
  parseWorkflowReferences,
  workflowReference,
  workflowReferenceMessage,
} from "../src/features/workflows/reference";

describe("workflow references", () => {
  const workflow = {
    workflow_id: 'wf_release&review"',
    title: "Ship <release> & review",
  };

  test("serializes a workflow as escaped XML", () => {
    expect(workflowReference(workflow)).toBe(
      '<workflow workflow_id="wf_release&amp;review&quot;">Ship &lt;release&gt; &amp; review</workflow>',
    );
  });

  test("places workflow references before the existing draft in their added order", () => {
    expect(
      workflowReferenceMessage(
        [workflow, { workflow_id: "wf_second", title: "Second" }],
        "Please investigate",
      ),
    ).toBe(
      '<workflow workflow_id="wf_release&amp;review&quot;">Ship &lt;release&gt; &amp; review</workflow>\n<workflow workflow_id="wf_second">Second</workflow>\nPlease investigate',
    );
  });

  test("leaves manually pasted workflow markup unchanged", () => {
    const pasted = '<workflow workflow_id="manual">Pasted workflow</workflow>';
    expect(workflowReferenceMessage([], pasted)).toBe(pasted);
  });

  test("parses multiple workflow references while preserving surrounding text", () => {
    expect(
      parseWorkflowReferences(
        'Before\n<workflow workflow_id="wf_one">First &amp; ready</workflow>\nBetween\n<workflow workflow_id="wf_two">Second</workflow>\nAfter',
      ),
    ).toEqual([
      { kind: "text", text: "Before\n" },
      { kind: "workflow", workflow: { workflow_id: "wf_one", title: "First & ready" } },
      { kind: "text", text: "\nBetween\n" },
      { kind: "workflow", workflow: { workflow_id: "wf_two", title: "Second" } },
      { kind: "text", text: "\nAfter" },
    ]);
  });

  test("leaves malformed workflow elements as text", () => {
    const content = '<workflow workflow_id="wf_one" extra="value">First</workflow>';
    expect(parseWorkflowReferences(content)).toEqual([{ kind: "text", text: content }]);
  });
});
