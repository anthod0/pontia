import { describe, expect, test } from "vitest";
import { workflowReference, withWorkflowReference } from "../src/features/workflows/reference";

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

  test("places a workflow reference before the existing draft", () => {
    expect(withWorkflowReference("Please investigate", workflow)).toBe(
      '<workflow workflow_id="wf_release&amp;review&quot;">Ship &lt;release&gt; &amp; review</workflow>\nPlease investigate',
    );
  });
});
