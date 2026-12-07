import { MAX_ATTACHMENTS, MAX_MESSAGE_LENGTH } from "@pontia/cowork-contract/constants";
import {
  MENTION_KINDS,
  REQUEST_STATUSES,
  PRESENCE_PREFERENCES,
  BOT_AVATAR_COLORS,
  BOT_AVATAR_SHAPES,
} from "@pontia/cowork-contract/enums";
import { z } from "zod";
import { fail } from "./types";
export const id = z.uuidv7().lowercase();
export const replyRequestId = z.uuidv7().toLowerCase();
const attachmentIds = z.array(z.uuidv7().toLowerCase());
const name = z.string().trim().min(1).max(100);
export const teamInput = z.object({
  name,
  slug: z
    .string()
    .regex(/^[a-z0-9-]{3,48}$/)
    .optional(),
});
export const teamUpdateInput = z.object({
  avatar_url: z.never().optional(),
  name: name.optional(),
  description: z.string().max(2000).optional(),
});
export const transferOwnerInput = z.object({ member_user_id: id });
export const channelCreateInput = teamInput.extend({
  kind: z.enum(["channel", "forum"]).optional(),
  topic: z.string().max(1000).optional(),
});
export const channelUpdateInput = z.object({
  name: name.optional(),
  topic: z.string().max(1000).optional(),
});
export const dmCreateInput = z.object({ peer_user_id: id });
export const readWatermarkInput = z.object({ seq: z.int().nonnegative() });
export const inviteInput = z.object({
  label: z.string().max(100).optional(),
  expires_at: z.iso
    .datetime()
    .refine((v) => Date.parse(v) > Date.now())
    .transform((v) => new Date(v).toISOString())
    .nullish(),
  max_uses: z.int().positive().nullish(),
});
export const botInput = z.object({
  device_id: id,
  local_bot_id: z.string().trim().min(1).max(128),
  name,
  description: z.string().max(2000).optional(),
  avatar_shape: z.enum(BOT_AVATAR_SHAPES).optional(),
  avatar_color: z.enum(BOT_AVATAR_COLORS).optional(),
});
export const botMetadataInput = z.object({
  displayName: name.optional(),
  description: botInput.shape.description.nullable(),
  avatarShape: botInput.shape.avatar_shape,
  avatarColor: botInput.shape.avatar_color,
});
export const defaultBotInput = z.union([botInput, z.object({ bot: z.null() })]);

export const messageInput = z
  .object({
    body: z.string().max(MAX_MESSAGE_LENGTH).default(""),
    attachment_ids: attachmentIds.optional(),
    reply_to: id.optional(),
    mentions: z
      .array(z.object({ target_kind: z.enum(MENTION_KINDS), target_id: id }))
      .max(32)
      .default([]),
  })
  .refine((v) => !!v.body.trim() || !!v.attachment_ids?.length);
export const topicCreateInput = z.union([
  z.strictObject({ name, parent_message_id: id }),
  messageInput.safeExtend({
    name,
    reply_to: z.never().optional(),
    parent_message_id: z.never().optional(),
  }),
]);
export type TopicInput = z.infer<typeof topicCreateInput>;
export const topicPaging = z.object({
  status: z.enum(["open", "closed"]).optional(),
  cursor: z
    .string()
    .regex(/^\d{4}-\d{2}-\d{2}T[\d:.]+Z\|[a-f0-9-]{36}$/)
    .optional(),
  limit: z.coerce.number().int().min(1).max(100).default(50),
});
export const messageEditInput = z.object({ body: z.string().max(MAX_MESSAGE_LENGTH) });
export const inboxSummaryQuery = z.object({
  team_id: id.optional(),
  current_device_id: id.optional(),
  current_bot_id: botInput.shape.local_bot_id.optional(),
});
export const presenceInput = z.object({ preference: z.enum(PRESENCE_PREFERENCES) });
export const snapshotQuery = z.object({
  channel_id: id.optional(),
  feed: z.enum(["0", "1"]).optional(),
});
export const deliveryInput = z.object({
  target_team_bot_id: id,
  expected_message_version: z.int().positive(),
  owner_instruction: z.string().max(2000).default(""),
});
export const receiptInput = z.object({
  target_team_bot_id: id,
  expected_message_version: z.int().positive(),
  delivered_prompt_text: z.string().min(1).max(100000),
  local_bot_message_id: z.string().trim().min(1).max(128),
});
export const dismissInput = z.object({ rejection_reason: z.string().max(2000).optional() });
export const paging = z
  .object({
    cursor: z.coerce.number().int().positive().optional(),
    after_sync_seq: z.coerce.number().int().nonnegative().optional(),
    after_seq: z.coerce.number().int().nonnegative().optional(),
    limit: z.coerce.number().int().min(1).max(100).default(50),
  })
  .refine((p) => p.cursor === undefined || p.after_seq === undefined);
export const inboxFilter = z.object({
  team_id: id.optional(),
  status: z.enum(REQUEST_STATUSES).optional(),
  target_device_id: id.optional(),
  target_local_bot_id: z.string().optional(),
});
export function parse<T>(schema: z.ZodType<T>, value: unknown): T {
  const result = schema.safeParse(value);
  return result.success ? result.data : fail("invalid_input");
}
export type BotInput = z.infer<typeof botInput>;
export type MessageInput = z.infer<typeof messageInput>;
export type Delivery = z.infer<typeof deliveryInput>;
export type Receipt = z.infer<typeof receiptInput>;
export type Paging = z.infer<typeof paging>;
export const fileInput = z.object({
  filename: z
    .string()
    .min(1)
    .max(255)
    .refine((v) => !/[\p{Cc}/\\]/u.test(v) && v !== "." && v !== ".." && v.isWellFormed()),
  size_bytes: z.int().nonnegative(),
  sha256: z.string().regex(/^[a-f0-9]{64}$/),
  content_type: z
    .string()
    .max(255)
    .transform((v) => v.split(";", 1)[0].trim().toLowerCase() || "application/octet-stream")
    .pipe(z.string().regex(/^[a-z0-9!#$%&'*+.^_`|~-]+\/[a-z0-9!#$%&'*+.^_`|~-]+$/)),
  width: z.int().positive().nullish(),
  height: z.int().positive().nullish(),
});
export type FileInput = z.infer<typeof fileInput>;

export const contextInput = z.object({
  userId: id,
  requestId: replyRequestId,
  limit: z.int().min(1).max(50).default(20),
  before: z.uuidv7().toLowerCase().optional(),
});
export type ContextInput = z.infer<typeof contextInput>;

export const returnInput = z
  .object({
    userId: id,
    requestId: replyRequestId,
    body: z.string().max(MAX_MESSAGE_LENGTH),
    attachmentIds: attachmentIds.max(MAX_ATTACHMENTS).optional(),
  })
  .refine((v) => !!v.body.trim() || !!v.attachmentIds?.length);
export const returnFiles = fileInput.array().min(1).max(MAX_ATTACHMENTS);
