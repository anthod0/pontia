import * as tickets from "../files/tickets";
import { download, putVerified } from "../files/transfer";
import { uploadGrant } from "../files/upload-grant";
import { type coworkApp, json } from "../http";
import { team } from "../directory";
import { fileInput, id, parse } from "../validation";
import { fail } from "../types";
export function filesRoutes(app: ReturnType<typeof coworkApp>) {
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
}
