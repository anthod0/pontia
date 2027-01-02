#!/usr/bin/env bun

import { createHash, randomBytes } from "node:crypto";
import { createInterface } from "node:readline/promises";
import { UUID_V7_PATTERN, WranglerD1Client } from "./set-edge-access";

const tunnel = "wss://cf.edge.pontia.dev/tunnel";
const domain = "pontia.run";

export async function provisionRelay(
  owner: string,
  legacyOwners: string,
  d1: Pick<WranglerD1Client, "execute">,
) {
  if (!UUID_V7_PATTERN.test(owner)) throw new Error("Expected a lowercase UUIDv7 user ID.");
  if (legacyOwners.split(",").some((id) => id.trim() === owner)) {
    throw new Error("Choose a user outside LEGACY_EDGE_DNS_OWNER_IDS.");
  }

  const id = Bun.randomUUIDv7();
  const secret = randomBytes(32).toString("base64url");
  const hash = createHash("sha256").update(secret).digest("base64url");
  const insert = await d1.execute(`
    INSERT INTO edges (id, user_id, name, access_scope, tunnel_url, service_credential_hash,
                       preview_enabled, preview_label, preview_base_hostname)
    SELECT '${id}', id, 'Cloudflare', 'private', '${tunnel}', '${hash}', 1, NULL, '${domain}'
    FROM users WHERE id = '${owner}' AND EXISTS (SELECT 1 FROM accounts WHERE user_id = users.id)
    ON CONFLICT(tunnel_url) DO NOTHING
    RETURNING id;`);
  const created = insert.results?.[0];
  if (created && typeof created === "object" && "id" in created && created.id === id) {
    return { id, credential: `pec_v1_${id}_${secret}` };
  }

  const existing = await d1.execute(`
    SELECT id FROM edges WHERE tunnel_url = '${tunnel}' AND user_id = '${owner}'
      AND preview_enabled = 1 AND preview_label IS NULL AND preview_base_hostname = '${domain}'
      AND EXISTS (SELECT 1 FROM accounts WHERE user_id = '${owner}');`);
  const row = existing.results?.[0];
  if (!row || typeof row !== "object" || !("id" in row) || typeof row.id !== "string") {
    throw new Error("Check the owner's linked login account and existing relay registration.");
  }
  return { id: row.id, credential: null };
}

async function main() {
  const [owner, flag, value, ...extra] = process.argv.slice(2);
  if (!owner || flag !== "--preview-domain" || value !== domain || extra.length) {
    throw new Error("Usage: ./scripts/provision-relay.ts <user-id> --preview-domain pontia.run");
  }
  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    throw new Error("This command requires an interactive terminal.");
  }
  const legacyOwners = process.env.LEGACY_EDGE_DNS_OWNER_IDS;
  if (legacyOwners === undefined) {
    throw new Error("Set LEGACY_EDGE_DNS_OWNER_IDS to Cloud's production value (empty if unset).");
  }
  const prompt = createInterface({ input: process.stdin, output: process.stdout });
  try {
    const answer = await prompt.question(
      `Register ${tunnel} as private in production for ${owner}? Type "yes" to proceed: `,
    );
    if (answer.trim() !== "yes") return;
  } finally {
    prompt.close();
  }
  const { id, credential } = await provisionRelay(owner, legacyOwners, new WranglerD1Client());
  console.log(`Set the pontia-relay plaintext Worker variable EDGE_ID=${id}`);
  console.log(
    credential
      ? `Save this credential now (shown once): ${credential}`
      : "Already registered. Keep the existing credential and access scope.",
  );
  console.log("cd apps/relay");
  if (credential) console.log("bun run wrangler secret put EDGE_SERVICE_CREDENTIAL");
  console.log("bun run wrangler secret put E2E_CAPABILITY_VERIFICATION_KEY");
  console.log("bun run wrangler secret put PREVIEW_VPS_ROUTES");
}

if (import.meta.main) {
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
