import { z } from "zod";
import { fail } from "./types";
export const id = z.uuidv7().lowercase();
const name = z.string().trim().min(1).max(100);
export const teamInput = z.object({
  name,
  slug: z
    .string()
    .regex(/^[a-z0-9-]{3,48}$/)
    .optional(),
});
export const inviteInput = z.object({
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
});
export const bodyText = z
  .string()
  .min(1)
  .max(16000)
  .refine((v) => !!v.trim());
export const messageInput = z.object({
  body: bodyText,
  mentions: z
    .array(z.object({ target_kind: z.literal("team_bot"), target_id: id }))
    .max(32)
    .default([]),
});
export const deliveryInput = z.object({
  target_team_bot_id: id,
  expected_message_version: z.int().positive(),
  owner_instruction: z.string().max(2000).default(""),
});
export const receiptInput = z.object({
  target_team_bot_id: id,
  expected_message_version: z.int().positive(),
  delivered_prompt_text: z.string().min(1).max(22000),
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
  status: z.enum(["pending", "delivered", "returned", "dismissed"]).optional(),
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
