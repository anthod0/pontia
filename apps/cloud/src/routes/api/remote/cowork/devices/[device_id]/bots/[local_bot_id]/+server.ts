import { deviceBot } from "./route";
import type { RequestHandler } from "./$types";

export const DELETE: RequestHandler = (event) =>
  deviceBot(event, (service, bot) => service.deleteDeviceBot(bot));

export const PATCH: RequestHandler = (event) =>
  deviceBot(event, (service, bot, input) => {
    const { display_name, description, avatar_shape, avatar_color } = input;
    return service.updateDeviceBotMetadata({
      ...bot,
      displayName: display_name,
      description,
      avatarShape: avatar_shape,
      avatarColor: avatar_color,
    });
  });
