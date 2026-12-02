import { beforeEach, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
import { coworkAttentionIndex, teams, users } from "../src/lib/server/db/schema";
import { testDatabase } from "./database";

const database = testDatabase();
const mention = {
  id: "message:recipient",
  userId: "recipient",
  teamId: "team",
  channelId: "channel",
  channelName: "General",
  attentionKind: "mention",
  messageId: "message",
  messageSeq: 7,
  actorUserId: "owner",
  actorDisplayName: "Owner",
  previewText: "Hello",
  syncSeq: 9,
} as const;

beforeEach(async () => {
  await database.db.insert(users).values([{ id: "owner" }, { id: "recipient" }]);
  await database.db.insert(teams).values({
    id: "team",
    ownerUserId: "owner",
    slug: "team",
    name: "Team",
    doObjectId: "object",
    status: "active",
    syncSeq: 1,
  });
  await database.db.insert(coworkAttentionIndex).values(mention);
});

test("stores mentions and DMs with unread and timestamp defaults", async () => {
  const dm = { ...mention, id: "team:channel:recipient", attentionKind: "dm" } as const;
  await database.db.insert(coworkAttentionIndex).values(dm);
  const timestamp = expect.stringMatching(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/);
  const defaults = { unreadCount: 1, createdAt: timestamp, updatedAt: timestamp };
  expect(
    await database.db.select().from(coworkAttentionIndex).orderBy(coworkAttentionIndex.id),
  ).toEqual([
    { ...mention, ...defaults },
    { ...dm, ...defaults },
  ]);
});

test("rejects an unknown attention kind", async () => {
  await expect(
    database.binding.prepare("UPDATE cowork_attention_index SET attention_kind = 'reply'").run(),
  ).rejects.toThrow(/CHECK constraint failed: cowork_attention_kind_check/);
});

test("rejects an unread count below one", async () => {
  await expect(
    database.binding.prepare("UPDATE cowork_attention_index SET unread_count = 0").run(),
  ).rejects.toThrow(/CHECK constraint failed: cowork_attention_unread_count_check/);
});

test("deleting the recipient removes their attention row", async () => {
  await database.db.delete(users).where(eq(users.id, "recipient"));
  expect(await database.db.select().from(coworkAttentionIndex)).toEqual([]);
});

test("deleting the team removes its attention row", async () => {
  await database.db.delete(teams).where(eq(teams.id, "team"));
  expect(await database.db.select().from(coworkAttentionIndex)).toEqual([]);
});
