import { deviceBot } from "../route";
import type { RequestHandler } from "./$types";

export const PUT: RequestHandler = (event) =>
  deviceBot(event, (service, bot, input) => {
    const workStatus = input.work_status;
    return service.updateDeviceBotStatus({ ...bot, workStatus });
  });
