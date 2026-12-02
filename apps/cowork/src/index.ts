import { WorkerEntrypoint } from "cloudflare:workers";
import { base64url } from "jose";
import { coworkApp, json } from "./http";
import {
  createTeam,
  hashCode,
  invitation,
  listInbox,
  listTeams,
  requestTeam,
  team,
} from "./directory";
import {
  bodyText,
  botInput,
  deliveryInput,
  dismissInput,
  id,
  inboxFilter,
  inviteInput,
  messageInput,
  paging,
  parse,
  receiptInput,
  teamInput,
} from "./validation";
import { domainError, fail, type Env, type ReturnInput } from "./types";
export { TeamDurableObject } from "./do/team";
const app = coworkApp();
app.use("/teams/:tid/*", async (c, next) => {
  c.set("team", await team(c.env, c.req.param("tid")));
  await next();
});
app.get("/teams", async (c) => c.json({ teams: await listTeams(c.env.DB, c.var.actor.userId) }));
app.post("/teams", async (c) =>
  c.json(await createTeam(c.env, c.var.actor, await json(c, teamInput)), 201),
);
app.post("/teams/:tid/invites", async (c) => {
  const input = await json(c, inviteInput);
  const code = base64url.encode(crypto.getRandomValues(new Uint8Array(32)));
  const result = await c.var.team.createInvite(
    c.var.actor.userId,
    await hashCode(code),
    code.slice(-4),
    input.max_uses ?? null,
    input.expires_at ?? null,
  );
  return c.json({ ...result, code }, 201);
});
app.get("/invites/:code", async (c) => {
  const { hash, client } = await invitation(c.env, c.req.param("code"));
  return c.json(await client.preview(hash));
});
app.post("/invites/:code/join", async (c) => {
  const { hash, client } = await invitation(c.env, c.req.param("code"));
  return c.json(await client.join(c.var.actor, hash));
});
app.get("/teams/:tid/members", async (c) => c.json(await c.var.team.members(c.var.actor.userId)));
app.post("/teams/:tid/bots", async (c) => {
  const input = await json(c, botInput),
    user = c.var.actor.userId;
  if (
    !(await c.env.DB.prepare("SELECT id FROM devices WHERE id=? AND user_id=?")
      .bind(input.device_id, user)
      .first())
  )
    fail("forbidden");
  return c.json(await c.var.team.addBot(user, input), 201);
});
app.delete("/teams/:tid/bots/:bid", async (c) =>
  c.json(await c.var.team.removeBot(c.var.actor.userId, parse(id, c.req.param("bid")))),
);
app.get("/teams/:tid/channels/:cid/messages", async (c) =>
  c.json(
    await c.var.team.messages(
      c.var.actor.userId,
      parse(id, c.req.param("cid")),
      parse(paging, c.req.query()),
    ),
  ),
);
app.post("/teams/:tid/channels/:cid/messages", async (c) =>
  c.json(
    await c.var.team.send(
      c.var.actor.userId,
      parse(id, c.req.param("cid")),
      await json(c, messageInput),
    ),
    201,
  ),
);
app.get("/inbox", async (c) =>
  c.json({
    items: await listInbox(c.env.DB, c.var.actor.userId, parse(inboxFilter, c.req.query())),
  }),
);
app.post("/teams/:tid/requests/:rid/verify-delivery", async (c) =>
  c.json(
    await c.var.team.verifyDelivery(
      c.var.actor.userId,
      parse(id, c.req.param("rid")),
      await json(c, deliveryInput),
    ),
  ),
);
app.post("/teams/:tid/requests/:rid/receipt", async (c) =>
  c.json(
    await c.var.team.recordReceipt(
      c.var.actor.userId,
      parse(id, c.req.param("rid")),
      await json(c, receiptInput),
    ),
  ),
);
app.post("/teams/:tid/requests/:rid/dismiss", async (c) =>
  c.json(
    await c.var.team.dismiss(
      c.var.actor.userId,
      parse(id, c.req.param("rid")),
      (await json(c, dismissInput)).rejection_reason ?? null,
    ),
  ),
);
export default app;
export class CoworkInternalRpc extends WorkerEntrypoint<Env> {
  async publishReturn(input: ReturnInput) {
    try {
      parse(id, input.requestId);
      parse(id, input.userId);
      parse(bodyText, input.body);
      const client = await requestTeam(this.env, input.requestId);
      return { status: 200 as const, ...(await client.publishReturn(input)) };
    } catch (error) {
      const failure = domainError(error);
      if (failure) return failure;
      throw error;
    }
  }
}
