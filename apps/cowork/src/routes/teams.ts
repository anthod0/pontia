import { newInviteCode } from "../invite-code";
import { botView } from "../bot-view";
import { type coworkApp, json, socketRequest } from "../http";
import { createTeam, deviceOwnedByUser, invitation, listTeams, team } from "../directory";
import {
  botInput,
  id,
  inviteInput,
  parse,
  teamInput,
  teamUpdateInput,
  transferOwnerInput,
  defaultBotInput,
  snapshotQuery,
  presenceInput,
} from "../validation";
import { fail } from "../types";
export function teamsRoutes(app: ReturnType<typeof coworkApp>) {
  app.get("/teams/:tid/ws", async (c) => {
    const { client: stub } = await team(c.env, c.req.param("tid"), { member: c.var.actor.userId });
    return stub.fetch(socketRequest(c));
  });
  app.delete("/teams/:tid", async (c) => {
    const { client } = await team(c.env, c.req.param("tid"), { includeArchived: true });
    return c.json(await client.deleteTeam(c.var.actor));
  });
  app.use("/teams/:tid/*", async (c, next) => {
    const { client, allowPermanentInvites } = await team(c.env, c.req.param("tid"));
    c.set("team", client);
    c.set("allowPermanentInvites", allowPermanentInvites);
    await next();
  });
  app.get("/teams", async (c) => c.json({ teams: await listTeams(c.env.DB, c.var.actor.userId) }));
  app.post("/teams", async (c) =>
    c.json(await createTeam(c.env, c.var.actor, await json(c, teamInput)), 201),
  );
  app.post("/teams/:tid/invites", async (c) => {
    const input = await json(c, inviteInput);
    const code = newInviteCode();
    const result = await c.var.team.createInvite(
      c.var.actor,
      code,
      input.max_uses ?? null,
      input.expires_at ?? null,
      input.label ?? null,
      c.var.allowPermanentInvites,
    );
    return c.json({ ...result, code }, 201);
  });
  app.get("/invites/:code", async (c) => {
    const { code, client, maxMembers } = await invitation(c.env, c.req.param("code"));
    return c.json(await client.preview(code, maxMembers, c.var.actor));
  });
  app.post("/invites/:code/join", async (c) => {
    const { code, client, maxMembers } = await invitation(c.env, c.req.param("code"));
    return c.json(await client.join(c.var.actor, code, maxMembers));
  });
  app.get("/teams/:tid/members", async (c) => {
    const { members, bots } = await c.var.team.members(c.var.actor);
    const view = await botView(c.env.DB, c.var.actor.userId, bots);
    return c.json({ members, bots: bots.map(view) });
  });
  app.post("/teams/:tid/bots", async (c) => {
    const input = await json(c, botInput);
    if (!(await deviceOwnedByUser(c.env.DB, input.device_id, c.var.actor.userId)))
      fail("forbidden");
    return c.json(await c.var.team.addBot(c.var.actor, input), 201);
  });
  app.delete("/teams/:tid/bots/:bid", async (c) =>
    c.json(await c.var.team.removeBot(c.var.actor, parse(id, c.req.param("bid")))),
  );
  app.put("/teams/:tid/avatar", async (c) =>
    c.json(await c.var.team.uploadAvatar(c.var.actor, await c.req.arrayBuffer())),
  );
  app.delete("/teams/:tid/avatar", async (c) =>
    c.json(await c.var.team.updateTeam(c.var.actor, { avatar_url: null })),
  );
  app.patch("/teams/:tid", async (c) =>
    c.json(await c.var.team.updateTeam(c.var.actor, await json(c, teamUpdateInput))),
  );
  app.post("/teams/:tid/onboarding/dismiss", async (c) =>
    c.json(await c.var.team.dismissOnboarding(c.var.actor)),
  );
  app.post("/teams/:tid/transfer-owner", async (c) =>
    c.json(
      await c.var.team.transferOwner(
        c.var.actor,
        (await json(c, transferOwnerInput)).member_user_id,
      ),
    ),
  );
  app.delete("/teams/:tid/members/me", async (c) =>
    c.json(await c.var.team.leaveTeam(c.var.actor)),
  );
  app.delete("/teams/:tid/members/:uid", async (c) =>
    c.json(await c.var.team.removeMember(c.var.actor, parse(id, c.req.param("uid")))),
  );
  app.post("/teams/:tid/archive", async (c) => c.json(await c.var.team.archiveTeam(c.var.actor)));
  app.patch("/teams/:tid/me/presence", async (c) =>
    c.json(await c.var.team.setPresence(c.var.actor, (await json(c, presenceInput)).preference)),
  );
  app.get("/teams/:tid/snapshot", async (c) => {
    const query = parse(snapshotQuery, c.req.query());
    const snapshot = await c.var.team.snapshot(c.var.actor, query.channel_id, query.feed !== "0");
    const defaultBot = snapshot.my_default_bot.bot;
    const view = await botView(c.env.DB, c.var.actor.userId, [...snapshot.bots, defaultBot]);
    return c.json({
      ...snapshot,
      bots: snapshot.bots.map(view),
      my_default_bot: { ...snapshot.my_default_bot, bot: defaultBot && view(defaultBot) },
      team: { ...snapshot.team, allow_permanent_invites: c.var.allowPermanentInvites },
    });
  });
  app.get("/teams/:tid/invites", async (c) =>
    c.json({ invites: await c.var.team.listInvites(c.var.actor) }),
  );
  app.delete("/teams/:tid/invites/:iid", async (c) =>
    c.json(await c.var.team.revokeInvite(c.var.actor, parse(id, c.req.param("iid")))),
  );
  app.get("/teams/:tid/me/default-bot", async (c) => {
    const result = await c.var.team.getMyDefaultBot(c.var.actor);
    const view = await botView(c.env.DB, c.var.actor.userId, [result.bot]);
    return c.json({ ...result, bot: result.bot && view(result.bot) });
  });
  app.put("/teams/:tid/me/default-bot", async (c) => {
    const input = await json(c, defaultBotInput);
    if (
      "device_id" in input &&
      !(await deviceOwnedByUser(c.env.DB, input.device_id, c.var.actor.userId))
    )
      fail("forbidden");
    return c.json(await c.var.team.setMyDefaultBot(c.var.actor, input));
  });
}
