import { expect, test } from "bun:test";
import { isRedirect, type RequestHandler } from "@sveltejs/kit";
import { paraglideMiddleware } from "../src/lib/paraglide/server";
import { GET as codex } from "../src/routes/docs/codex/+server";
import { GET as mobile } from "../src/routes/docs/mobile-remote-control-and-approvals/+server";
import { GET as background } from "../src/routes/docs/background-sessions-and-multi-machine-recovery/+server";
import { GET as privacy } from "../src/routes/docs/local-authentication-and-privacy/+server";
import { GET as multiplayer } from "../src/routes/blog/multiplayer-ai-workspace/+server";
import { GET as ade } from "../src/routes/blog/why-you-need-an-ade/+server";
import { GET as orchestrator } from "../src/routes/blog/coding-agent-orchestrator-lead-bot-helpers/+server";
import { GET as inbox } from "../src/routes/blog/team-messaging-ai-agent-inbox/+server";

async function requestRedirect(
  path: string,
  GET: RequestHandler<Record<string, never>, never>,
): Promise<Response> {
  return paraglideMiddleware(
    new Request(`https://pontia.dev${path}`),
    async ({ request, locale }) => {
      try {
        await GET({ locals: { locale }, url: new URL(request.url) } as Parameters<typeof GET>[0]);
      } catch (cause) {
        if (!isRedirect(cause)) throw cause;
        return new Response(null, {
          status: cause.status,
          headers: { location: cause.location },
        });
      }
      throw new Error("Expected a redirect");
    },
  );
}

for (const [source, destination, handler] of [
  ["docs/codex", "docs/agent-clients/codex", codex],
  ["docs/mobile-remote-control-and-approvals", "docs/dashboard", mobile],
  ["docs/background-sessions-and-multi-machine-recovery", "docs/dashboard", background],
  ["docs/local-authentication-and-privacy", "docs/security", privacy],
  ["blog/multiplayer-ai-workspace", "blog/beyond-slack-bots-local-coding-agents", multiplayer],
  ["blog/why-you-need-an-ade", "blog/parallel-coding-agents-solo-rust-ts-monorepo", ade],
  [
    "blog/coding-agent-orchestrator-lead-bot-helpers",
    "blog/local-coding-agent-workflow-task-dag-vs-loop",
    orchestrator,
  ],
  ["blog/team-messaging-ai-agent-inbox", "blog/beyond-slack-bots-local-coding-agents", inbox],
] as const) {
  test.each(["", "/zh", "/ja", "/pt-br"])(`redirects %s/${source} permanently`, async (prefix) => {
    const response = await requestRedirect(`${prefix}/${source}`, handler);
    expect(response.status).toBe(301);
    expect(response.headers.get("location")).toBe(`${prefix}/${destination}`);
  });
}
