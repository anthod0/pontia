import type { ResolvedTheme } from "$lib/theme";

let pending = Promise.resolve();
let nextId = 0;

export function renderMermaid(text: string, theme: ResolvedTheme, signal: AbortSignal) {
  // Mermaid's theme and temporary drawing state are global.
  const result = pending.then(async () => {
    signal.throwIfAborted();
    const { default: mermaid } = await import("mermaid");
    signal.throwIfAborted();
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      suppressErrorRendering: true,
      htmlLabels: false,
      theme: theme === "dark" ? "dark" : "default",
      secure: [
        ...(mermaid.mermaidAPI.defaultConfig.secure ?? []),
        "theme",
        "themeCSS",
        "themeVariables",
        "dompurifyConfig",
        "htmlLabels",
      ],
    });
    const stage = document.createElement("div");
    stage.style.cssText = "position:fixed;inset:0;visibility:hidden;pointer-events:none";
    document.body.append(stage);
    try {
      const { svg } = await mermaid.render(`pontia-mermaid-${++nextId}`, text, stage);
      const root = new DOMParser().parseFromString(svg, "image/svg+xml").documentElement;
      if (!(root instanceof SVGSVGElement)) throw new Error("Invalid Mermaid SVG");
      return {
        src: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`,
        width: root.viewBox.baseVal.width,
      };
    } finally {
      stage.remove();
    }
  });
  pending = result.then(
    () => {},
    () => {},
  );
  return result;
}
