import { cleanupCoworkStorage } from "./cowork-storage";
import { retryDeviceUnbinds } from "./device-unbind";
import { isCoworkRegionBlocked } from "@pontia/cowork-contract/constants";
import { coworkApp } from "./http";
import type { Env } from "./types";
import { filesRoutes } from "./routes/files";
import { teamsRoutes } from "./routes/teams";
import { inboxRoutes } from "./routes/inbox";
import { channelsRoutes } from "./routes/channels";
export { TeamDurableObject } from "./do/team";
export { CoworkInternalRpc } from "./rpc";
const app = coworkApp();
filesRoutes(app);
teamsRoutes(app);
channelsRoutes(app);
inboxRoutes(app);
export default {
  async scheduled(controller, env) {
    await Promise.all([
      cleanupCoworkStorage(new Date(controller.scheduledTime), env),
      retryDeviceUnbinds(env),
    ]);
  },
  fetch(request, env, ctx) {
    const country = request.cf?.country ?? request.headers.get("cf-ipcountry");
    if (isCoworkRegionBlocked(country)) return new Response("Not Found", { status: 404 });
    return app.fetch(request, env, ctx);
  },
} satisfies ExportedHandler<Env>;
