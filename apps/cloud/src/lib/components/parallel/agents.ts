import { claude, codex, pi, type Agent } from "$lib/bot-stories";

export const opencode: Agent = {
  client: "OpenCode",
  logo: "/client-logos/opencode.svg",
  darkLogo: "/client-logos/opencode-dark.svg",
};

/** Every supported Agent Client with its docs page, in the order the page lists them. */
export const clients: (Agent & { docs: string })[] = [
  { ...claude, docs: "claude" },
  { ...codex, docs: "codex" },
  { ...opencode, docs: "opencode" },
  { client: "Antigravity", logo: "/client-logos/google-antigravity.svg", docs: "antigravity" },
  { client: "Grok Build", logo: "/client-logos/grok-build.svg", docs: "grok" },
  { client: "Kiro", logo: "/client-logos/kiro.svg", docs: "kiro" },
  { ...pi, docs: "pi" },
];

export { claude, codex, pi };

/** The Bot that carries the page's story; its shape and colour match the homepage cast. */
export const juno = { name: "Juno", shape: "drop", color: "#458588" } as const;
