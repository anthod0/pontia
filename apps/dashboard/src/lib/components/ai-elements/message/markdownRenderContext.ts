import { getContext, setContext } from "svelte";

export interface MarkdownRenderContext {
  deferHeavyRendering: boolean;
}

const markdownRenderContext = Symbol("markdown-render-context");

export function getMarkdownRenderContext(): MarkdownRenderContext | undefined {
  return getContext(markdownRenderContext);
}

export function setMarkdownRenderContext(context: MarkdownRenderContext): void {
  setContext(markdownRenderContext, context);
}
