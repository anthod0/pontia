import { type coworkApp, json } from "../http";
import { deviceOwnedByUser, getInboxItemDetail, getInboxSummary, listInbox } from "../directory";
import {
  deliveryInput,
  dismissInput,
  id,
  inboxFilter,
  parse,
  receiptInput,
  inboxSummaryQuery,
} from "../validation";
import { fail } from "../types";
export function inboxRoutes(app: ReturnType<typeof coworkApp>) {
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
  app.post("/teams/:tid/requests/:rid/withdraw", async (c) =>
    c.json(await c.var.team.withdraw(c.var.actor, parse(id, c.req.param("rid")))),
  );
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
}
