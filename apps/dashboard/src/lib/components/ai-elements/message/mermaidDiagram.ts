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
    // Mermaid inserts classDef styles into the live stage before returning the SVG.
    const source = text.replace(/\b(?:classDef|linkStyle|style)\s+[^\r\n]*/gi, (statement) => {
      const safe = statement.replace(/url\([^()\r\n]*\)/gi, (url) =>
        hasExternalCss(url) ? "none" : url,
      );
      if (hasExternalCss(safe)) throw new Error("Unsafe Mermaid CSS");
      return safe;
    });

    const stage = document.createElement("div");
    stage.style.cssText = "position:fixed;inset:0;visibility:hidden;pointer-events:none";
    document.body.append(stage);
    try {
      const { svg } = await mermaid.render(`pontia-mermaid-${++nextId}`, source, stage);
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

function hasExternalCss(css: string): boolean {
  const normalized = css
    .replace(/url\([ \t\r\n\f]*(["']?)#[\w.:-]+\1[ \t\r\n\f]*\)/gi, "")
    .replace(/\\([0-9a-f]{1,6})[ \t\r\n\f]?|\\(.)/gi, (_, hex, char) =>
      hex ? String.fromCharCode(parseInt(hex, 16)) : char,
    );
  return /@import|@font-face|(?:url|src|image-set|image)\s*\(/i.test(normalized);
}

function sanitizeStylesheet(css: string): string {
  if (!hasExternalCss(css)) return css;

  const sheet = new CSSStyleSheet();
  sheet.replaceSync(css);
  return Array.from(sheet.cssRules, (rule) => {
    if (rule instanceof CSSStyleRule) {
      for (const property of Array.from(rule.style)) {
        if (hasExternalCss(rule.style.getPropertyValue(property)))
          rule.style.removeProperty(property);
      }
    }
    return hasExternalCss(rule.cssText) ? "" : rule.cssText;
  }).join("\n");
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
    if (element.localName === "style") {
      element.textContent = sanitizeStylesheet(element.textContent ?? "");
    }
    for (const attribute of Array.from(element.attributes)) {
      const name = attribute.name.toLowerCase();
      const value = attribute.value.trim();
      if (name.startsWith("on")) {
        element.removeAttribute(attribute.name);
      } else if ((name === "href" || name === "xlink:href") && value && !value.startsWith("#")) {
        element.removeAttribute(attribute.name);
      } else if (name === "style" && hasExternalCss(value)) {
        element.removeAttribute(attribute.name);
      }
    }
  }

  return new XMLSerializer().serializeToString(root);
}
