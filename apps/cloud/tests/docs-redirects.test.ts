import { expect, test } from "bun:test";
import { isRedirect, type RequestHandler } from "@sveltejs/kit";
import { paraglideMiddleware } from "../src/lib/paraglide/server";
import { GET as codex } from "../src/routes/docs/codex/+server";
import { GET as mobile } from "../src/routes/docs/mobile-remote-control-and-approvals/+server";
import { GET as background } from "../src/routes/docs/background-sessions-and-multi-machine-recovery/+server";
import { GET as privacy } from "../src/routes/docs/local-authentication-and-privacy/+server";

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
  ["codex", "agent-clients/codex", codex],
  ["mobile-remote-control-and-approvals", "dashboard", mobile],
  ["background-sessions-and-multi-machine-recovery", "dashboard", background],
  ["local-authentication-and-privacy", "security", privacy],
] as const) {
  test.each(["", "/zh", "/ja", "/pt-br"])(
    `redirects %s/docs/${source} permanently`,
    async (prefix) => {
      const response = await requestRedirect(`${prefix}/docs/${source}`, handler);
      expect(response.status).toBe(301);
      expect(response.headers.get("location")).toBe(`${prefix}/docs/${destination}`);
    },
  );
}
