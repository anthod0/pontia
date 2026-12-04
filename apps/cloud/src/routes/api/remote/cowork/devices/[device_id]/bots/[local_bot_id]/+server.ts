import { deviceBot } from "./route";
import type { RequestHandler } from "./$types";

export const DELETE: RequestHandler = (event) =>
  deviceBot(event, (service, bot) => service.deleteDeviceBot(bot));

export const PATCH: RequestHandler = (event) =>
  deviceBot(event, (service, bot, input) => {
    const { display_name, description, avatar_shape, avatar_color } = input;
    if (
      display_name === undefined &&
      description === undefined &&
      avatar_shape === undefined &&
      avatar_color === undefined
    )
      return null;
    if (
      display_name !== undefined &&
      (typeof display_name !== "string" || !display_name.trim() || display_name.trim().length > 100)
    )
      return null;
    if (description !== undefined && description !== null && typeof description !== "string")
      return null;
    if (avatar_shape !== undefined && typeof avatar_shape !== "string") return null;
    if (avatar_color !== undefined && typeof avatar_color !== "string") return null;
    return service.updateDeviceBotMetadata({
      ...bot,
      displayName: display_name?.trim(),
      description,
      avatarShape: avatar_shape,
      avatarColor: avatar_color,
    });
  });
