import { deviceBot } from "../route";
import type { RequestHandler } from "./$types";

export const PUT: RequestHandler = (event) =>
  deviceBot(event, (service, bot, input) => {
    const workStatus = input.work_status;
    if (workStatus !== "idle" && workStatus !== "processing" && workStatus !== "offline")
      return null;
    return service.updateDeviceBotStatus({ ...bot, workStatus });
  });
