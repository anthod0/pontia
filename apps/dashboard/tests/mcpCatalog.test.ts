import { existsSync } from "node:fs";
import { expect, test } from "vitest";
import { cards, cardsForLocale, loadCatalog, presetInput } from "../src/pages/mcp/catalog";
import { languages } from "../src/lib/i18n";

test.each(["zh-CN", "en", "ja"] as const)("groups presets in config order for %s", (locale) => {
  const cn = [
    "feishu",
    "amap",
    "baidu-maps",
    "tencent-location",
    "aliyun",
    "edgeone",
    "volcengine-ark",
    "pixso",
  ];
  const global = [
    "github",
    "notion",
    "linear",
    "slack",
    "gmail",
    "google-drive",
    "google-calendar",
    "google-docs",
    "vercel",
    "cloudflare",
    "supabase",
    "stripe",
    "sentry",
    "atlassian",
    "paypal",
    "paddle",
    "netlify",
    "mongodb",
    "posthog",
    "neon",
    "huggingface",
    "fly",
    "spaceship",
    "firecrawl",
    "tavily",
    "elevenlabs",
    "suno",
    "heygen",
    "canva",
    "framer",
    "runway",
    "lottiefiles",
    "icons8",
    "typefully",
    "webflow",
    "resend",
    "mailchimp",
    "beehiiv",
    "brevo",
    "apify",
    "brightdata",
    "openalex",
    "consensus",
    "lovable",
    "mux",
    "spline",
    "vimeo",
    "fal",
  ];
  expect(cardsForLocale(locale).map((card) => card.name)).toEqual(
    locale === "zh-CN" ? [...cn, ...global] : [...global, ...cn],
  );
});

test("catalog entries have unique IDs and endpoints, matching icon assets and localized copy", async () => {
  expect(new Set(cards.map((card) => card.name)).size).toBe(cards.length);
  expect(new Set(cards.map((card) => card.url)).size).toBe(cards.length);
  for (const card of cards) {
    expect(new URL(card.url).protocol).toBe("https:");
    expect(existsSync(`public/mcp-icons/${card.name}.svg`)).toBe(typeof card.icon === "string");
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    for (const card of cards) {
      expect(copy.descriptions[card.name]).toBeTruthy();
      expect(copy[card.category]).toBeTruthy();
    }
  }
});

test("design apps use OAuth, including Canva with guided client credentials", async () => {
  const design = cards.filter((card) => card.category === "design");
  expect(design.map((card) => card.name)).toEqual([
    "pixso",
    "elevenlabs",
    "suno",
    "heygen",
    "canva",
    "framer",
    "runway",
    "lottiefiles",
    "icons8",
    "mux",
    "spline",
    "vimeo",
    "fal",
  ]);
  for (const card of design) {
    expect(card.setup.kind).toBe(card.name === "canva" ? "guided_secret" : "oauth_auto");
    expect(presetInput(card, []).auth_mode).toBe("oauth");
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    for (const card of design) expect(copy.keywords[card.name]).toBeTruthy();
    expect(copy.guided.canva).toBeTruthy();
  }
});

test("cloud and development presets use OAuth or guided bearer tokens", async () => {
  const ids = ["lovable", "huggingface", "supabase", "fly", "spaceship", "mongodb"] as const;
  for (const id of ids) {
    const card = cards.find((entry) => entry.name === id)!;
    const token = id === "huggingface" || id === "supabase";
    expect(presetInput(card, []).auth_mode).toBe(token ? "none" : "oauth");
    if (token) {
      expect(card.setup).toMatchObject({
        kind: "guided_secret",
        header: "Authorization",
        prefix: "Bearer ",
      });
    } else expect(card.setup.kind).toBe(id === "spaceship" ? "oauth_loopback" : "oauth_auto");
    for (const { value } of languages) {
      const copy = await loadCatalog(value);
      expect(copy.keywords[id]).toBeTruthy();
      if (token) expect(copy.guided.tokens.instructions[id]).toBeTruthy();
    }
  }
});

test("publishing and email apps use automatic OAuth except for Brevo’s MCP token", async () => {
  const ids = ["typefully", "webflow", "beehiiv", "mailchimp", "brevo", "resend"] as const;
  for (const id of ids) {
    const card = cards.find((entry) => entry.name === id)!;
    expect(card.region).toBe("global");
    if (id === "brevo") {
      expect(card.setup).toMatchObject({
        kind: "guided_secret",
        header: "Authorization",
        prefix: "Bearer ",
      });
    } else expect(card.setup.kind).toBe("oauth_auto");
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    for (const id of ids) {
      expect(copy.titles[id]).toBeTruthy();
      expect(copy.keywords[id]).toBeTruthy();
    }
    expect(copy.guided.tokens.instructions.brevo).toBeTruthy();
  }
});

test("Google Workspace apps use guided OAuth with product-specific endpoints", async () => {
  const apps = {
    gmail: "gmail",
    "google-drive": "drive",
    "google-calendar": "calendar",
    "google-docs": "docs",
  };
  for (const [id, product] of Object.entries(apps)) {
    const card = cards.find((entry) => entry.name === id)!;
    expect(card).toMatchObject({
      region: "global",
      category: "productivity",
      url: `https://${product}mcp.googleapis.com/mcp/v1`,
      setup: {
        kind: "guided_secret",
        instructions: "googleWorkspace",
        keyUrl: "https://developers.google.com/workspace/guides/configure-mcp-servers",
      },
    });
    expect(presetInput(card, []).auth_mode).toBe("oauth");
  }
  for (const { value } of languages) {
    const copy = await loadCatalog(value);
    expect(copy.guided.googleWorkspace).toContain("Use this client for an AI-powered agent");
    for (const id of Object.keys(apps) as (keyof typeof apps)[]) {
      expect(copy.titles[id]).toBeTruthy();
      expect(copy.keywords[id]).toBeTruthy();
    }
  }
});

test("the CLI matches Dashboard authentication for every catalog app", async () => {
  const { default: connections } = await import("../src/pages/mcp/catalog/connections.json");
  expect(Object.keys(connections).sort()).toEqual(cards.map((c) => c.name).sort());
  for (const card of cards) {
    expect(connections[card.name]).toStrictEqual({
      url: card.url,
      auth: presetInput(card, []).auth_mode,
      ...("query" in card.setup && { query: card.setup.query }),
      ...("clientId" in card.setup && { client: card.setup.clientId }),
    });
  }
});

test("Aliyun connects to the OpenAPI MCP gateway with OAuth", () => {
  const aliyun = cards.find((card) => card.name === "aliyun")!;
  expect(presetInput(aliyun, [])).toMatchObject({
    preset_id: "aliyun",
    url: "https://openapi-mcp.cn-hangzhou.aliyuncs.com/mcp",
    auth_mode: "oauth",
  });
});
