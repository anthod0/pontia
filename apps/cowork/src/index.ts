import { botView } from "./bot-view";
import * as tickets from "./files/tickets";
import { download, putVerified } from "./files/transfer";
import { metadata, type FileRow } from "./do/files";
import { fileInput } from "./validation";
import { WorkerEntrypoint } from "cloudflare:workers";
import { base64url } from "jose";
import { coworkApp, json, socketRequest } from "./http";
import {
  createTeam,
  fanOutDeviceBot,
  deviceOwnedByUser,
  getInboxItemDetail,
  getInboxSummary,
  notifyTeamsDeviceRemoved,
  hashCode,
  invitation,
  listInbox,
  listTeams,
  requestTeam,
  team,
} from "./directory";
import {
  returnFiles,
  returnInput,
  botInput,
  botMetadataInput,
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
  teamUpdateInput,
  transferOwnerInput,
  channelCreateInput,
  channelUpdateInput,
  dmCreateInput,
  readWatermarkInput,
  defaultBotInput,
  botStatusInput,
  messageEditInput,
  inboxSummaryQuery,
  snapshotQuery,
  presenceInput,
} from "./validation";
import {
  domainError,
  fail,
  type Env,
  type BotMetadata,
  type BotWorkStatus,
  type DeviceBot,
  type DeviceUnbindInput,
  type ReturnInput,
} from "./types";
export { TeamDurableObject } from "./do/team";
async function uploadGrant(env: Env, user: string, team: string, file: FileRow, cliUpload = false) {
  if (file.status === "uploaded")
    return { file_id: file.id, deduplicated: true, upload_url: null, file: metadata(file) };
  const grant = await tickets.issue(env.JWT_SECRET, "upload", team, user, file, cliUpload);
  return {
    file_id: file.id,
    deduplicated: false,
    upload_url: grant.url,
    expires_at: grant.expires_at,
  };
}
const app = coworkApp();
app.get("/teams/:tid/ws", async (c) => {
  const { client: stub } = await team(c.env, c.req.param("tid"), { member: c.var.actor.userId });
  return stub.fetch(socketRequest(c));
});
app.post("/teams/:tid/channels/:cid/files", async (c) => {
  if (!(await c.env.FILE_INIT_RATE_LIMIT.limit({ key: c.var.actor.userId })).success)
    fail("rate_limited");
  const { client, quota } = await team(c.env, c.req.param("tid"), { includeArchived: true });
  const { team_id, file } = await client.reserveFile(
    c.var.actor,
    parse(id, c.req.param("cid")),
    await json(c, fileInput),
    quota,
  );
  return c.json(await uploadGrant(c.env, c.var.actor.userId, team_id, file), 201);
});
app.on("PUT", ["/uploads", "/uploads/"], async (c) => {
  const grant = await tickets.verify(
    c.env.JWT_SECRET,
    "upload",
    c.req.query("token") ?? fail("unauthorized"),
  );
  const stub = c.env.TEAM_DO.get(c.env.TEAM_DO.idFromName(grant.team));
  const file = await stub.authorizeUpload(grant.user, grant.file);
  const completion = putVerified(
    c.env.COWORK_FILES,
    file,
    c.req.raw.body ?? new Blob([]).stream(),
  ).then((info) => stub.completeUpload(grant.user, grant.file, file.r2_key, info));
  c.executionCtx.waitUntil(completion.catch(() => {}));
  return c.json(await completion);
});
app.delete("/teams/:tid/files/:fid", async (c) => {
  const { client } = await team(c.env, c.req.param("tid"), { includeArchived: true });
  return c.json(await client.deleteFile(c.var.actor, parse(id, c.req.param("fid"))));
});
app.get("/teams/:tid/files/:fid", async (c) => {
  const { client } = await team(c.env, c.req.param("tid"), { includeArchived: true });
  const file = await client.readFile(c.var.actor.userId, parse(id, c.req.param("fid")));
  return download(c.env.COWORK_FILES, file, c.req.header("If-None-Match"));
});
app.post("/teams/:tid/files/:fid/download-ticket", async (c) => {
  const { client } = await team(c.env, c.req.param("tid"), { includeArchived: true });
  const file = await client.readFile(c.var.actor.userId, parse(id, c.req.param("fid")));
  const grant = await tickets.issue(
    c.env.JWT_SECRET,
    "download",
    file.r2_key.split("/")[1],
    c.var.actor.userId,
    file,
  );
  return c.json({ download_url: grant.url, expires_at: grant.expires_at });
});
app.get("/downloads", async (c) => {
  const grant = await tickets.verify(
    c.env.JWT_SECRET,
    "download",
    c.req.query("ticket") ?? fail("unauthorized"),
  );
  const stub = c.env.TEAM_DO.get(c.env.TEAM_DO.idFromName(grant.team));
  return download(
    c.env.COWORK_FILES,
    await stub.readFile(grant.user, grant.file),
    c.req.header("If-None-Match"),
  );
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
  const code = base64url.encode(crypto.getRandomValues(new Uint8Array(32)));
  const result = await c.var.team.createInvite(
    c.var.actor,
    await hashCode(code),
    code.slice(-4),
    input.max_uses ?? null,
    input.expires_at ?? null,
    input.label ?? null,
    c.var.allowPermanentInvites,
  );
  return c.json({ ...result, code }, 201);
});
app.get("/invites/:code", async (c) => {
  const { hash, client, maxMembers } = await invitation(c.env, c.req.param("code"));
  return c.json(await client.preview(hash, maxMembers, c.var.actor));
});
app.post("/invites/:code/join", async (c) => {
  const { hash, client, maxMembers } = await invitation(c.env, c.req.param("code"));
  return c.json(await client.join(c.var.actor, hash, maxMembers));
});
app.get("/teams/:tid/members", async (c) => {
  const { members, bots } = await c.var.team.members(c.var.actor);
  const view = await botView(c.env.DB, c.var.actor.userId, bots);
  return c.json({ members, bots: bots.map(view) });
});
app.post("/teams/:tid/bots", async (c) => {
  const input = await json(c, botInput);
  if (!(await deviceOwnedByUser(c.env.DB, input.device_id, c.var.actor.userId))) fail("forbidden");
  return c.json(await c.var.team.addBot(c.var.actor, input), 201);
});
app.delete("/teams/:tid/bots/:bid", async (c) =>
  c.json(await c.var.team.removeBot(c.var.actor, parse(id, c.req.param("bid")))),
);
app.get("/teams/:tid/channels/:cid/messages", async (c) =>
  c.json(
    await c.var.team.messages(
      c.var.actor,
      parse(id, c.req.param("cid")),
      parse(paging, c.req.query()),
    ),
  ),
);
app.post("/teams/:tid/channels/:cid/messages", async (c) =>
  c.json(
    await c.var.team.send(c.var.actor, parse(id, c.req.param("cid")), await json(c, messageInput)),
    201,
  ),
);
app.get("/inbox", async (c) =>
  c.json({
    items: await listInbox(c.env.DB, c.var.actor.userId, parse(inboxFilter, c.req.query())),
  }),
);
app.post("/teams/:tid/requests/:rid/verify-delivery", async (c) => {
  const result = await c.var.team.verifyDelivery(
    c.var.actor,
    parse(id, c.req.param("rid")),
    await json(c, deliveryInput),
  );
  if (!(await deviceOwnedByUser(c.env.DB, result.target_device_id, c.var.actor.userId))) {
    await c.var.team.unbindDeviceBots(result.target_device_id, c.var.actor.userId);
    fail("invalid_state");
  }
  return c.json(result);
});
app.post("/teams/:tid/requests/:rid/receipt", async (c) =>
  c.json(
    await c.var.team.recordReceipt(
      c.var.actor,
      parse(id, c.req.param("rid")),
      await json(c, receiptInput),
    ),
  ),
);
app.post("/teams/:tid/requests/:rid/dismiss", async (c) =>
  c.json(
    await c.var.team.dismiss(
      c.var.actor,
      parse(id, c.req.param("rid")),
      (await json(c, dismissInput)).rejection_reason ?? null,
    ),
  ),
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
    await c.var.team.transferOwner(c.var.actor, (await json(c, transferOwnerInput)).member_user_id),
  ),
);
app.delete("/teams/:tid/members/me", async (c) => c.json(await c.var.team.leaveTeam(c.var.actor)));
app.delete("/teams/:tid/members/:uid", async (c) =>
  c.json(await c.var.team.removeMember(c.var.actor, parse(id, c.req.param("uid")))),
);
app.post("/teams/:tid/archive", async (c) => c.json(await c.var.team.archiveTeam(c.var.actor)));
app.patch("/teams/:tid/me/presence", async (c) =>
  c.json(await c.var.team.setPresence(c.var.actor, (await json(c, presenceInput)).preference)),
);
app.get("/teams/:tid/snapshot", async (c) => {
  const snapshot = await c.var.team.snapshot(
    c.var.actor,
    parse(snapshotQuery, c.req.query()).channel_id,
  );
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
app.get("/teams/:tid/channels", async (c) =>
  c.json({ channels: await c.var.team.listChannels(c.var.actor) }),
);
app.post("/teams/:tid/channels", async (c) =>
  c.json(await c.var.team.createChannel(c.var.actor, await json(c, channelCreateInput)), 201),
);
app.patch("/teams/:tid/channels/:cid", async (c) =>
  c.json(
    await c.var.team.updateChannel(
      c.var.actor,
      parse(id, c.req.param("cid")),
      await json(c, channelUpdateInput),
    ),
  ),
);
app.delete("/teams/:tid/channels/:cid", async (c) =>
  c.json(await c.var.team.archiveChannel(c.var.actor, parse(id, c.req.param("cid")))),
);
app.post("/teams/:tid/dms", async (c) =>
  c.json(
    await c.var.team.createOrGetDm(c.var.actor, (await json(c, dmCreateInput)).peer_user_id),
    201,
  ),
);
app.post("/teams/:tid/channels/:cid/read", async (c) =>
  c.json(
    await c.var.team.markChannelRead(
      c.var.actor,
      parse(id, c.req.param("cid")),
      (await json(c, readWatermarkInput)).seq,
    ),
  ),
);
app.get("/teams/:tid/me/default-bot", async (c) => {
  const result = await c.var.team.getMyDefaultBot(c.var.actor);
  const view = await botView(c.env.DB, c.var.actor.userId, [result.bot]);
  return c.json({ ...result, bot: result.bot && view(result.bot) });
});
app.put("/teams/:tid/bots/:bid/status", async (c) =>
  c.json(
    await c.var.team.updateBotStatus(
      c.var.actor,
      parse(id, c.req.param("bid")),
      (await json(c, botStatusInput)).work_status,
    ),
  ),
);
app.patch("/teams/:tid/channels/:cid/messages/:mid", async (c) =>
  c.json(
    await c.var.team.editMessage(
      c.var.actor,
      parse(id, c.req.param("cid")),
      parse(id, c.req.param("mid")),
      (await json(c, messageEditInput)).body,
    ),
  ),
);
app.delete("/teams/:tid/channels/:cid/messages/:mid", async (c) =>
  c.json(
    await c.var.team.deleteMessage(
      c.var.actor,
      parse(id, c.req.param("cid")),
      parse(id, c.req.param("mid")),
    ),
  ),
);
app.post("/teams/:tid/requests/:rid/withdraw", async (c) =>
  c.json(await c.var.team.withdraw(c.var.actor, parse(id, c.req.param("rid")))),
);
app.post("/teams/:tid/invites/:iid/reset", async (c) => {
  const code = base64url.encode(crypto.getRandomValues(new Uint8Array(32)));
  const invite = await c.var.team.resetInvite(
    c.var.actor,
    parse(id, c.req.param("iid")),
    await hashCode(code),
    code.slice(-4),
    c.var.allowPermanentInvites,
  );
  return c.json({ ...invite, code });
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
app.get("/inbox/summary", async (c) =>
  c.json(
    await getInboxSummary(c.env.DB, c.var.actor.userId, parse(inboxSummaryQuery, c.req.query())),
  ),
);
app.get("/inbox/:item_id", async (c) => {
  const item = await getInboxItemDetail(
    c.env.DB,
    c.var.actor.userId,
    parse(id, c.req.param("item_id")),
  );
  return c.json(item ?? fail("not_found"));
});
export default {
  fetch(request, env, ctx) {
    const country = request.cf?.country ?? request.headers.get("cf-ipcountry");
    if (country?.toUpperCase() === "CN") return new Response("Not Found", { status: 404 });
    return app.fetch(request, env, ctx);
  },
} satisfies ExportedHandler<Env>;
export class CoworkInternalRpc extends WorkerEntrypoint<Env> {
  updateDeviceBotStatus({ workStatus, ...bot }: DeviceBot & { workStatus: BotWorkStatus }) {
    return fanOutDeviceBot(this.env, bot, { kind: "status", workStatus });
  }
  updateDeviceBotMetadata({ userId, deviceId, localBotId, ...metadata }: DeviceBot & BotMetadata) {
    const parsed = botMetadataInput.safeParse(metadata);
    if (!parsed.success) return { status: 400, error: "invalid_input" };
    return fanOutDeviceBot(
      this.env,
      { userId, deviceId, localBotId },
      { kind: "metadata", metadata: parsed.data },
    );
  }
  deleteDeviceBot(bot: DeviceBot) {
    return fanOutDeviceBot(this.env, bot, { kind: "delete" });
  }
  notifyTeamsDeviceRemoved(input: DeviceUnbindInput) {
    return notifyTeamsDeviceRemoved(this.env, input);
  }
  async createReturnUploadGrants(input: { userId: string; requestId: string; files: unknown }) {
    try {
      const user = parse(id, input.userId);
      const rid = parse(id, input.requestId);
      const files = parse(returnFiles, input.files);
      for (let i = 0; i < files.length; i++) {
        if (!(await this.env.FILE_INIT_RATE_LIMIT.limit({ key: user })).success)
          fail("rate_limited");
      }
      const { client, quota } = await requestTeam(this.env, rid);
      const rows = await client.reserveReturnFiles(user, rid, files, quota);
      const uploads = await Promise.all(
        rows.map(({ team_id, file }) => uploadGrant(this.env, user, team_id, file, true)),
      );
      return { status: 200 as const, uploads };
    } catch (error) {
      const failure = domainError(error);
      if (failure) return failure;
      throw error;
    }
  }
  async publishReturn(input: ReturnInput) {
    try {
      input = parse(returnInput, input);
      if (!(await this.env.COWORK_RATE_LIMIT.limit({ key: input.userId })).success)
        fail("rate_limited");
      const { client } = await requestTeam(this.env, input.requestId);
      return { status: 200 as const, ...(await client.publishReturn(input)) };
    } catch (error) {
      const failure = domainError(error);
      if (failure) return failure;
      throw error;
    }
  }
}
