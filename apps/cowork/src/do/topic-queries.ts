import type { TopicListItem, TopicStatus, TopicSummary } from "@pontia/cowork-contract/dto";

const activity = "coalesce(t.last_message_at,t.created_at)";
const projection = `SELECT t.id,t.archived_at,t.name,t.created_by,t.created_at,t.parent_channel_id,t.parent_message_id,t.opening_message_id,
  ${activity} AS last_message_at,
  (SELECT json_object('id',m.id,'body',m.body,'sender_user_id',m.sender_user_id,
    'sender_team_bot_id',CASE WHEN r.mention_kind='team_bot' THEN r.original_team_bot_id END,'created_at',m.created_at)
   FROM messages m LEFT JOIN inbox_requests r ON r.id=m.source_request_id WHERE m.channel_id=t.id AND m.deleted_at IS NULL AND m.id<>t.opening_message_id
   ORDER BY m.seq DESC LIMIT 1) AS preview`;

type TopicRow = Omit<TopicSummary, "latest_reply"> & { preview: string | null };
function summary<T extends TopicRow>({ preview, ...topic }: T) {
  return {
    ...topic,
    latest_reply: preview ? (JSON.parse(preview) as TopicSummary["latest_reply"]) : null,
  };
}
function summaries(sql: SqlStorage, filter: string, ...args: (string | number)[]): TopicSummary[] {
  return sql
    .exec<TopicRow>(projection + " FROM channels t WHERE t.kind='topic' AND " + filter, ...args)
    .toArray()
    .map(summary);
}
export function topicSummary(sql: SqlStorage, id: string) {
  return summaries(sql, "t.id=?", id)[0];
}
export function messageTopics(sql: SqlStorage, ids: string[]) {
  return summaries(
    sql,
    "t.parent_message_id IN (SELECT value FROM json_each(?))",
    JSON.stringify(ids),
  );
}
export function recentTopics(sql: SqlStorage) {
  return summaries(
    sql,
    `t.id IN (SELECT value FROM channels p,json_each((
    SELECT json_group_array(id) FROM (SELECT id FROM channels
      WHERE parent_channel_id=p.id AND kind='topic' AND archived_at IS NULL
      ORDER BY coalesce(last_message_at,created_at) DESC,id DESC LIMIT 5)
  )) WHERE p.kind='channel' AND p.archived_at IS NULL) ORDER BY t.parent_channel_id,${activity} DESC,t.id DESC`,
  );
}
export function topicPage(
  sql: SqlStorage,
  cid: string,
  limit: number,
  cursor?: string,
  status: TopicStatus = "open",
) {
  const keys = cursor?.split("|") ?? [];
  const rows = sql
    .exec<TopicRow & Pick<TopicListItem, "opening_preview">>(
      projection +
        `,CASE WHEN opening.deleted_at IS NULL THEN substr(opening.body,1,240) END AS opening_preview
    FROM channels t JOIN messages opening ON opening.id=t.opening_message_id
    WHERE t.kind='topic' AND t.parent_channel_id=? AND t.archived_at IS ${status === "closed" ? "NOT NULL" : "NULL"}
    ${cursor ? "AND (" + activity + ",t.id)<(?,?)" : ""}
    ORDER BY ${activity} DESC,t.id DESC LIMIT ?`,
      cid,
      ...keys,
      limit + 1,
    )
    .toArray()
    .map(summary);
  const topics = rows.slice(0, limit);
  const last = topics.at(-1);
  return {
    topics,
    next_cursor: rows.length > limit && last ? last.last_message_at + "|" + last.id : null,
  };
}
