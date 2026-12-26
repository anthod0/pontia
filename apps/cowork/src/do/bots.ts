import { v7 } from "uuid";
import { fail } from "../types";
import type { BotMetadata } from "@pontia/cowork-contract/rpc";
import type { BotWorkStatus } from "@pontia/cowork-contract/enums";
import type { BotInput } from "../validation";
import type { Outbox } from "./outbox";
import { assertActiveMember } from "./permissions";
import { closePendingWhere } from "./request-closer";

type PublicBot = {
  id: string;
  owner_user_id: string;
  name: string;
  description: string | null;
  avatar_color: string | null;
  avatar_shape: string | null;
  work_status: BotWorkStatus;
  work_status_updated_at: string | null;
};
const publicFields =
  "id,owner_user_id,name,description,avatar_shape,avatar_color,work_status,work_status_updated_at";

export function listTeamBots(sql: SqlStorage) {
  return sql
    .exec<PublicBot & { device_id: string; local_bot_id: string }>(
      `SELECT ${publicFields},device_id,local_bot_id FROM team_bots WHERE is_team_member=1 ORDER BY name,id`,
    )
    .toArray();
}

function upsertBot(
  out: Outbox,
  userId: string,
  input: BotInput,
  flag: "is_team_member" | "is_default_for_owner",
) {
  return (
    out.sql
      .exec<PublicBot>(
        `INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name,description,avatar_shape,avatar_color,is_team_member,is_default_for_owner)
    VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(device_id,local_bot_id) DO UPDATE SET ${flag}=1,
    name=excluded.name,description=excluded.description,avatar_shape=excluded.avatar_shape,
    avatar_color=excluded.avatar_color,updated_at=excluded.updated_at WHERE owner_user_id=excluded.owner_user_id
    RETURNING ${publicFields}`,
        v7(),
        userId,
        input.device_id,
        input.local_bot_id,
        input.name,
        input.description ?? null,
        input.avatar_shape ?? null,
        input.avatar_color ?? null,
        Number(flag === "is_team_member"),
        Number(flag === "is_default_for_owner"),
      )
      .toArray()[0] ?? fail("forbidden")
  );
}

export function addTeamBot(out: Outbox, userId: string, input: BotInput) {
  return out.transaction(() => {
    assertActiveMember(out.sql, userId);
    const bot = upsertBot(out, userId, input, "is_team_member");
    out.bot(bot.id, false);
    return { bot, event: { type: "bot.added", bot } as const };
  });
}

function ownedBot(sql: SqlStorage, userId: string, botId: string) {
  assertActiveMember(sql, userId);
  const bot =
    sql
      .exec<{
        owner_user_id: string;
        is_team_member: number;
        is_default_for_owner: number;
        work_status: BotWorkStatus;
        archived: number;
      }>(
        "SELECT owner_user_id,is_team_member,is_default_for_owner,work_status,archived FROM team_bots WHERE id=?",
        botId,
      )
      .toArray()[0] ?? fail("not_found");
  if (bot.owner_user_id !== userId) fail("forbidden");
  return bot;
}

export function removeTeamBot(out: Outbox, userId: string, botId: string) {
  return out.transaction(() => {
    const bot = ownedBot(out.sql, userId, botId);
    if (!bot.is_team_member) fail("not_found");
    out.sql.exec(
      "UPDATE team_bots SET is_team_member=0,updated_at=? WHERE id=?",
      new Date().toISOString(),
      botId,
    );
    closePendingWhere(
      out,
      "original_team_bot_id=? AND mention_kind='team_bot'",
      [botId],
      "bot_unbound",
    );
    out.bot(botId, bot.is_default_for_owner === 0);
    return { id: botId, event: { type: "bot.removed", bot_id: botId } as const };
  });
}

export function getMyDefaultBot(sql: SqlStorage, userId: string) {
  assertActiveMember(sql, userId);
  return memberDefaultBot(sql, userId);
}

export function memberDefaultBot(sql: SqlStorage, userId: string) {
  const bot =
    sql
      .exec<PublicBot & { device_id: string; local_bot_id: string; is_team_member: number }>(
        `SELECT ${publicFields},device_id,local_bot_id,is_team_member FROM team_bots WHERE owner_user_id=? AND is_default_for_owner=1`,
        userId,
      )
      .toArray()
      .at(0) ?? null;
  const { pending_proxy_count } = sql
    .exec<{ pending_proxy_count: number }>(
      "SELECT count(*) AS pending_proxy_count FROM inbox_requests WHERE status='pending' AND mention_kind='user' AND owner_user_id=?",
      userId,
    )
    .one();
  return { bot, pending_proxy_count };
}

export function setMyDefaultBot(out: Outbox, userId: string, input: BotInput | { bot: null }) {
  return out.transaction(() => {
    const { bot: old } = getMyDefaultBot(out.sql, userId);
    if (
      old &&
      ("bot" in input ||
        old.device_id !== input.device_id ||
        old.local_bot_id !== input.local_bot_id)
    ) {
      out.sql.exec(
        "UPDATE team_bots SET is_default_for_owner=0,updated_at=? WHERE id=?",
        new Date().toISOString(),
        old.id,
      );
      closePendingWhere(
        out,
        "original_team_bot_id=? AND mention_kind='user'",
        [old.id],
        "default_changed",
      );
      out.bot(old.id, old.is_team_member === 0);
    }
    if (!("bot" in input)) {
      const bot = upsertBot(out, userId, input, "is_default_for_owner");
      out.bot(bot.id, false);
    }
    return getMyDefaultBot(out.sql, userId);
  });
}

export function updateBotWorkStatus(
  sql: SqlStorage,
  userId: string,
  botId: string,
  status: BotWorkStatus | "archived",
) {
  const bot = ownedBot(sql, userId, botId);
  if (!bot.is_team_member && !bot.is_default_for_owner) fail("not_found");
  const archived = Number(status === "archived");
  const workStatus = status === "archived" ? "offline" : status;
  if (workStatus === bot.work_status && archived === bot.archived)
    return { id: botId, work_status: workStatus, event: null };
  sql.exec(
    "UPDATE team_bots SET archived=?,work_status=?,work_status_updated_at=? WHERE id=?",
    archived,
    workStatus,
    new Date().toISOString(),
    botId,
  );
  return {
    id: botId,
    work_status: workStatus,
    event:
      bot.is_team_member === 1
        ? ({ type: "bot.status_changed", bot_id: botId, work_status: workStatus } as const)
        : null,
  };
}

export function updateDeviceBotMetadata(out: Outbox, botId: string, patch: BotMetadata) {
  const bot = out.sql
    .exec<PublicBot & { is_team_member: number }>(
      `UPDATE team_bots SET name=COALESCE(?,name),
     description=CASE WHEN ? THEN ? ELSE description END,
     avatar_shape=COALESCE(?,avatar_shape),avatar_color=COALESCE(?,avatar_color),updated_at=?
     WHERE id=? AND ((?1 IS NOT NULL AND name IS NOT ?1) OR (?2 AND description IS NOT ?3)
       OR (?4 IS NOT NULL AND avatar_shape IS NOT ?4) OR (?5 IS NOT NULL AND avatar_color IS NOT ?5))
     RETURNING ${publicFields},is_team_member`,
      patch.displayName ?? null,
      Number(patch.description !== undefined),
      patch.description ?? null,
      patch.avatarShape ?? null,
      patch.avatarColor ?? null,
      new Date().toISOString(),
      botId,
    )
    .toArray()[0];
  if (!bot) return null;
  out.bot(botId);
  const { is_team_member, ...fields } = bot;
  return is_team_member ? { type: "bot.updated" as const, bot: fields } : null;
}

export function unbindDeviceBots(
  out: Outbox,
  deviceId: string,
  userId: string,
  localBotId?: string,
) {
  return out.transaction(() => {
    const bots = out.sql
      .exec<{ id: string; is_team_member: number }>(
        `SELECT id,is_team_member FROM team_bots WHERE device_id=? AND owner_user_id=?
    AND (? IS NULL OR local_bot_id=?) AND (is_team_member=1 OR is_default_for_owner=1) ORDER BY id`,
        deviceId,
        userId,
        localBotId ?? null,
        localBotId ?? null,
      )
      .toArray();
    const closedRequestIds: string[] = [];
    for (const { id } of bots) {
      out.sql.exec(
        "UPDATE team_bots SET is_team_member=0,is_default_for_owner=0,updated_at=? WHERE id=?",
        new Date().toISOString(),
        id,
      );
      const closed = closePendingWhere(
        out,
        "(target_team_bot_id=? OR original_team_bot_id=?)",
        [id, id],
        "bot_unbound",
      );
      closedRequestIds.push(...closed.map((row) => row.id));
      out.bot(id, true);
    }
    return {
      publicBotIds: bots.filter((bot) => bot.is_team_member === 1).map((bot) => bot.id),
      closedRequestIds,
    };
  });
}
