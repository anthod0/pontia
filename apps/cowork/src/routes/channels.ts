import { type coworkApp, json } from "../http";
import {
  id,
  topicCreateInput,
  topicPaging,
  messageInput,
  paging,
  parse,
  channelCreateInput,
  channelUpdateInput,
  dmCreateInput,
  readWatermarkInput,
  messageEditInput,
} from "../validation";
export function channelsRoutes(app: ReturnType<typeof coworkApp>) {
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
      await c.var.team.send(
        c.var.actor,
        parse(id, c.req.param("cid")),
        await json(c, messageInput),
      ),
      201,
    ),
  );
  app.get("/teams/:tid/channels", async (c) => c.json(await c.var.team.listChannels(c.var.actor)));
  app.post("/teams/:tid/channels", async (c) =>
    c.json(await c.var.team.createChannel(c.var.actor, await json(c, channelCreateInput)), 201),
  );
  app.post("/teams/:tid/channels/:cid/topics", async (c) => {
    const result = await c.var.team.createTopic(
      c.var.actor,
      parse(id, c.req.param("cid")),
      await json(c, topicCreateInput),
    );
    return "error" in result ? c.json(result, 409) : c.json(result, 201);
  });
  app.get("/teams/:tid/channels/:cid/topics", async (c) =>
    c.json(
      await c.var.team.listTopics(
        c.var.actor,
        parse(id, c.req.param("cid")),
        parse(topicPaging, c.req.query()),
      ),
    ),
  );
  app.get("/teams/:tid/topics/:topicId", async (c) =>
    c.json(await c.var.team.topicDetail(c.var.actor, parse(id, c.req.param("topicId")))),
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
  app.post("/teams/:tid/topics/:topicId/reopen", async (c) =>
    c.json(await c.var.team.reopenTopic(c.var.actor, parse(id, c.req.param("topicId")))),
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
}
