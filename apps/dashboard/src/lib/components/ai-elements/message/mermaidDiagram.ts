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
      look: "neo",
      theme: theme === "dark" ? "neo-dark" : "neutral",
      secure: [
        ...(mermaid.mermaidAPI.defaultConfig.secure ?? []),
        "look",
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
      return { svg: sanitizeSvg(svg) };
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

function sanitizeSvg(svg: string): string {
  const document = new DOMParser().parseFromString(svg, "image/svg+xml");
  const root = document.documentElement;
  if (root.localName !== "svg" || document.querySelector("parsererror")) {
    throw new Error("Invalid Mermaid SVG");
  }

  document
    .querySelectorAll("script, foreignObject, iframe, object, embed, audio, video")
    .forEach((element) => element.remove());

  for (const element of document.querySelectorAll("*")) {
    for (const attribute of Array.from(element.attributes)) {
      const name = attribute.name.toLowerCase();
      const value = attribute.value.trim();
      if (name.startsWith("on")) {
        element.removeAttribute(attribute.name);
      } else if ((name === "href" || name === "xlink:href") && value && !value.startsWith("#")) {
        element.removeAttribute(attribute.name);
      } else if (name === "style" && /url\((?!["']?#)/i.test(value)) {
        element.removeAttribute(attribute.name);
      }
    }
  }

  return new XMLSerializer().serializeToString(root);
}
