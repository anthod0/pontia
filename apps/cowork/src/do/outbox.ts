type Value = string | number | null;
type Row = Record<string, Value>;
const keys = {
  teams: ["id"],
  cowork_attention_index: ["id"],
  team_memberships: ["team_id", "user_id"],
  team_invite_routes: ["team_id", "invite_id"],
  team_bot_bindings: ["team_id", "team_bot_id"],
  cowork_inbox_index: ["request_id"],
} as const;
type Projection = keyof typeof keys;
type Event =
  | Projection
  | "backfill_user_mention"
  | "redact_inbox_message"
  | "edit_attention_preview"
  | "redact_attention_message"
  | "remove_member_inbox"
  | "remove_binding"
  | "remove_member_bindings"
  | "clear_channel_attention"
  | "clear_user_attention";

type Entry = {
  seq: number;
  event_type: Event;
  entity_key: string;
  payload_json: string;
  attempts: number;
  next_retry_at: number;
};
const pending = "dead_letter_at IS NULL";
const redaction = "event_type IN ('redact_inbox_message','redact_attention_message')";
const fields = "seq,event_type,entity_key,payload_json,attempts,next_retry_at";

export class Outbox {
  enqueued = 0;
  requestChanges = 0;
  private flushing?: Promise<void>;
  private requested = false;

  constructor(
    private storage: DurableObjectStorage,
    private db: D1Database,
  ) {}
  get sql() {
    return this.storage.sql;
  }

  transaction<T>(change: () => T) {
    return this.storage.transactionSync(change);
  }

  private enqueue(table: Event, key: string, row: Row) {
    this.enqueued++;
    this.sql.exec(
      "INSERT INTO d1_sync_outbox(sync_epoch,event_type,entity_key,payload_json) SELECT sync_epoch,?,?,? FROM team_meta",
      table,
      key,
      JSON.stringify(row),
    );
  }
  team() {
    const row = this.sql
      .exec<Row>(`SELECT team_id AS id,name,description,avatar_url,owner_user_id,status,sync_epoch AS sync_seq,
   (SELECT COUNT(*) FROM team_members WHERE status='active') AS member_count,updated_at FROM team_meta`)
      .one();
    this.enqueue("teams", String(row.id), row);
  }
  membership(user: string, lastChannelId?: string) {
    const row = this.sql
      .exec<Row>(
        `SELECT user_id,role,m.status,joined_at,t.team_id,t.sync_epoch AS sync_seq,t.updated_at,
   coalesce(?,c.id) AS last_channel_id,
   CASE WHEN ? IS NOT NULL THEN t.updated_at END AS last_visited_at,
   (SELECT coalesce(SUM(unread_mention_count),0) FROM channel_members WHERE user_id=m.user_id) AS unread_attention_count,
   (SELECT COUNT(*) FROM inbox_requests WHERE owner_user_id=m.user_id AND status='pending') AS pending_inbox_count,
   (SELECT COUNT(*) FROM inbox_requests WHERE owner_user_id=m.user_id AND status='delivered') AS in_progress_inbox_count,
   (SELECT COUNT(*) FROM inbox_requests WHERE owner_user_id=m.user_id AND status IN ('dismissed','returned')) AS completed_inbox_count
   FROM team_members m,team_meta t,channels c WHERE user_id=? AND c.is_default=1`,
        lastChannelId ?? null,
        lastChannelId ?? null,
        user,
      )
      .one();
    this.enqueue("team_memberships", user, row);
  }
  invite(code: string) {
    this.enqueue(
      "team_invite_routes",
      code,
      this.sql
        .exec<Row>(
          "SELECT code,team_id,i.id AS invite_id,expires_at,revoked_at FROM team_invites i,team_meta WHERE code=?",
          code,
        )
        .one(),
    );
  }
  bot(id: string, remove?: boolean) {
    const { is_team_member, is_default_for_owner, ...row } = this.sql
      .exec<Row>(
        "SELECT team_id,b.id AS team_bot_id,b.owner_user_id,device_id,local_bot_id,is_team_member,is_default_for_owner,b.name AS bot_name,b.updated_at FROM team_bots b,team_meta WHERE b.id=?",
        id,
      )
      .one();
    this.enqueue(
      (remove ?? !(is_team_member || is_default_for_owner))
        ? "remove_binding"
        : "team_bot_bindings",
      id,
      row,
    );
  }
  private teamVersion() {
    return this.sql
      .exec<{ team_id: string; sync_seq: number }>(
        "SELECT team_id,sync_epoch AS sync_seq FROM team_meta",
      )
      .one();
  }
  attentionUpsert(row: Row & { id: string }) {
    this.enqueue("cowork_attention_index", row.id, { ...row, ...this.teamVersion() });
  }
  attentionClearByChannel(userId: string, channelId: string, maxSeq: number) {
    this.enqueue("clear_channel_attention", userId, {
      ...this.teamVersion(),
      user_id: userId,
      channel_id: channelId,
      max_seq: maxSeq,
    });
  }
  attentionClearUser(userId: string) {
    this.enqueue("clear_user_attention", userId, { ...this.teamVersion(), user_id: userId });
  }
  removeMemberProjections(userId: string) {
    this.enqueue("remove_member_bindings", userId, { ...this.teamVersion(), user_id: userId });
    this.enqueue("remove_member_inbox", userId, { ...this.teamVersion(), user_id: userId });
    this.attentionClearUser(userId);
  }
  editAttentionPreview(messageId: string, preview: string) {
    this.enqueue("edit_attention_preview", messageId, {
      ...this.teamVersion(),
      message_id: messageId,
      preview_text: preview,
    });
  }
  redactMessage(messageId: string) {
    // Retries may still hold snapshots from before the deletion.
    this.sql.exec(
      `UPDATE d1_sync_outbox SET payload_json=json_set(payload_json,'$.snapshot_body','','$.latest_body','','$.delivered_prompt_text',NULL,'$.attachments_json','[]','$.attachment_count',0)
       WHERE event_type='cowork_inbox_index' AND json_extract(payload_json,'$.source_message_id')=?`,
      messageId,
    );
    this.sql.exec(
      `DELETE FROM d1_sync_outbox WHERE event_type IN ('cowork_attention_index','edit_attention_preview') AND json_extract(payload_json,'$.message_id')=?`,
      messageId,
    );
    const row = { ...this.teamVersion(), message_id: messageId };
    this.enqueue("redact_inbox_message", messageId, row);
    this.enqueue("redact_attention_message", messageId, row);
  }
  request(id: string) {
    this.requestChanges++;
    const row = this.sql
      .exec<Row>(
        `SELECT r.id AS request_id,r.owner_user_id,t.team_id,r.status,r.rejection_reason,r.close_reason,r.channel_id,
   coalesce(p.name || ' / ' || c.name,c.name,'') AS channel_name,r.source_message_id,r.sender_user_id,coalesce(m.display_name,m.user_id) AS sender_display_name,r.sender_role_snapshot AS sender_role,r.mention_kind,
   r.target_team_bot_id,r.target_device_id,r.target_local_bot_id,b.name AS target_bot_name,r.snapshot_body,msg.body AS latest_body,
   r.latest_message_version,r.delivered_prompt_text,r.is_self_trigger,(r.latest_message_version>r.snapshot_message_version) AS source_edited,
   r.local_bot_message_id,r.expires_at,r.created_at,r.updated_at,t.sync_epoch AS sync_seq
   FROM inbox_requests r JOIN team_members m ON m.user_id=r.sender_user_id JOIN channels c ON c.id=r.channel_id LEFT JOIN channels p ON p.id=c.parent_channel_id
   JOIN team_bots b ON b.id=r.target_team_bot_id JOIN messages msg ON msg.id=r.source_message_id CROSS JOIN team_meta t WHERE r.id=?`,
        id,
      )
      .one();
    const attachments = this.sql
      .exec<Row>(
        "SELECT id,filename,size_bytes,content_type FROM team_files WHERE message_id=? ORDER BY sort_order,id",
        row.source_message_id,
      )
      .toArray();
    this.enqueue("cowork_inbox_index", id, {
      ...row,
      attachment_count: attachments.length,
      attachments_json: JSON.stringify(attachments),
    });
    this.membership(String(row.owner_user_id));
  }
  private statement(table: Event, row: Row) {
    if (table === "backfill_user_mention")
      return this.db
        .prepare("UPDATE cowork_inbox_index SET mention_kind='user' WHERE request_id=?")
        .bind(row.request_id);
    if (table === "redact_inbox_message")
      return this.db
        .prepare(
          "UPDATE cowork_inbox_index SET snapshot_body='',latest_body='',delivered_prompt_text=NULL,attachments_json='[]',attachment_count=0 WHERE team_id=? AND source_message_id=?",
        )
        .bind(row.team_id, row.message_id);
    if (table === "edit_attention_preview")
      return this.db
        .prepare(
          "UPDATE cowork_attention_index SET preview_text=?,sync_seq=? WHERE team_id=? AND message_id=? AND sync_seq<=?",
        )
        .bind(row.preview_text, row.sync_seq, row.team_id, row.message_id, row.sync_seq);
    if (table === "redact_attention_message")
      return this.db
        .prepare("DELETE FROM cowork_attention_index WHERE team_id=? AND message_id=?")
        .bind(row.team_id, row.message_id);
    if (table === "remove_member_inbox")
      return this.db
        .prepare("DELETE FROM cowork_inbox_index WHERE team_id=? AND owner_user_id=?")
        .bind(row.team_id, row.user_id);
    if (table === "remove_binding")
      return this.db
        .prepare("DELETE FROM team_bot_bindings WHERE team_id=? AND team_bot_id=?")
        .bind(row.team_id, row.team_bot_id);
    if (table === "remove_member_bindings")
      return this.db
        .prepare("DELETE FROM team_bot_bindings WHERE team_id=? AND owner_user_id=?")
        .bind(row.team_id, row.user_id);
    if (table === "clear_channel_attention" || table === "clear_user_attention") {
      const channel = table === "clear_channel_attention";
      return this.db
        .prepare(
          "DELETE FROM cowork_attention_index WHERE team_id=? AND user_id=? AND sync_seq<=?" +
            (channel ? " AND channel_id=? AND message_seq<=?" : ""),
        )
        .bind(
          row.team_id,
          row.user_id,
          row.sync_seq,
          ...(channel ? [row.channel_id, row.max_seq] : []),
        );
    }
    // Team creation reserves its directory row before initializing the DO.
    if (table === "teams") {
      const fields = [
        "name",
        "description",
        "avatar_url",
        "owner_user_id",
        "member_count",
        "status",
        "updated_at",
        "sync_seq",
      ].filter((k) => k in row);
      return this.db
        .prepare(
          `UPDATE teams SET ${fields.map((k) => k + "=?").join(",")} WHERE id=? AND sync_seq<=?`,
        )
        .bind(...fields.map((k) => row[k]), row.id, row.sync_seq);
    }
    const columns = Object.keys(row);
    const primary: readonly string[] = keys[table];
    const preserveVisit = table === "team_memberships" && !row.last_visited_at;
    const updates = columns
      .filter(
        (k) =>
          !primary.includes(k) &&
          !(preserveVisit && (k === "last_channel_id" || k === "last_visited_at")),
      )
      .map((k) => k + "=excluded." + k);
    const guard = "sync_seq" in row ? " WHERE excluded.sync_seq >= " + table + ".sync_seq" : "";
    const params = columns.map(() => "?").join(",");
    const checkDevice = table === "team_bot_bindings";
    const values = checkDevice
      ? `SELECT ${params} WHERE EXISTS (SELECT 1 FROM devices WHERE id=? AND user_id=?)`
      : `VALUES(${params})`;
    return this.db
      .prepare(`INSERT INTO ${table}(${columns.join(",")}) ${values}
   ON CONFLICT(${primary}) DO UPDATE SET ${updates.join(",")}${guard}`)
      .bind(...Object.values(row), ...(checkDevice ? [row.device_id, row.owner_user_id] : []));
  }
  flush(onFailure?: () => Promise<void>) {
    this.requested = true;
    this.flushing ??= Promise.resolve().then(async () => {
      try {
        do {
          this.requested = false;
          await this.drain(onFailure);
        } while (this.requested);
      } finally {
        this.flushing = undefined;
      }
    });
    return this.flushing;
  }

  private retry(entry: Entry, error: unknown) {
    const delay = [2, 5, 15, 60, 300][Math.min(entry.attempts, 4)];
    this.sql.exec(
      "UPDATE d1_sync_outbox SET attempts=attempts+1,next_retry_at=?,last_error=? WHERE seq=?",
      Date.now() + delay * 1000,
      String(error),
      entry.seq,
    );
  }

  private deadLetter(entry: Entry, error: unknown) {
    this.sql.exec(
      "UPDATE d1_sync_outbox SET dead_letter_at=?,attempts=attempts+1,last_error=? WHERE seq=?",
      Date.now(),
      String(error),
      entry.seq,
    );
    console.error({
      event: "outbox.dead_letter",
      seq: entry.seq,
      event_type: entry.event_type,
      entity_key: entry.entity_key,
      team_id: this.teamVersion().team_id,
      error: String(error),
    });
  }

  private async drain(onFailure?: () => Promise<void>) {
    for (;;) {
      let batch = this.sql
        .exec<Entry>(`SELECT ${fields} FROM d1_sync_outbox WHERE ${pending} ORDER BY seq LIMIT 50`)
        .toArray();
      if (!batch.length) return;
      if (batch[0].next_retry_at > Date.now()) {
        // Queued snapshots were scrubbed in the deletion transaction.
        batch = this.sql
          .exec<Entry>(
            `SELECT ${fields} FROM d1_sync_outbox WHERE ${pending} AND ${redaction} AND next_retry_at<=? ORDER BY seq LIMIT 50`,
            Date.now(),
          )
          .toArray();
        if (!batch.length) return;
      }
      try {
        await this.db.batch(
          batch.map((e) => this.statement(e.event_type, JSON.parse(e.payload_json))),
        );
      } catch (error) {
        if (batch[0].attempts < 2) {
          this.retry(batch[0], error);
          await onFailure?.();
          continue;
        }
        for (const { seq } of batch) {
          // A concurrent delete can remove attention events or scrub an inbox snapshot.
          const entry = this.sql
            .exec<Entry>(`SELECT ${fields} FROM d1_sync_outbox WHERE seq=? AND ${pending}`, seq)
            .toArray()[0];
          if (!entry) continue;
          let statement: D1PreparedStatement;
          try {
            statement = this.statement(entry.event_type, JSON.parse(entry.payload_json));
          } catch (error) {
            this.deadLetter(entry, error);
            continue;
          }
          try {
            await statement.run();
          } catch (error) {
            if (
              /SQLITE_CONSTRAINT|constraint failed|has no column named|no such column/i.test(
                String(error),
              )
            ) {
              this.deadLetter(entry, error);
              continue;
            }
            this.retry(entry, error);
            await onFailure?.();
            break;
          }
          this.sql.exec("DELETE FROM d1_sync_outbox WHERE seq=?", seq);
        }
        continue;
      }
      this.sql.exec(
        "DELETE FROM d1_sync_outbox WHERE seq IN (SELECT value FROM json_each(?))",
        JSON.stringify(batch.map((e) => e.seq)),
      );
    }
  }
}
