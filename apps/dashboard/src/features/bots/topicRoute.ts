import { page } from "$app/state";
import { navigate } from "$lib/navigation";

export function botTopicView(params: URLSearchParams) {
  const topic = params.get("topic");
  const filter = params.get("filter");
  return {
    mode: topic ? "detail" : params.get("view") === "topics" ? "list" : "stream",
    topic,
    filter: filter === "todo" || filter === "archived" ? filter : ("open" as const),
    message: params.get("message"),
  } as const;
}

export function openBotView(
  botId: string,
  view: { topic?: string; view?: "topics"; filter?: "todo" | "archived"; message?: string } = {},
  replaceState = false,
) {
  const params = new URLSearchParams(
    page.url.pathname.endsWith(`/bots/${encodeURIComponent(botId)}`) ? page.url.search : "",
  );
  if (params.get("topic") !== (view.topic ?? null)) params.delete("workflow");
  for (const key of ["topic", "view", "filter", "message"]) params.delete(key);
  return navigate(
    `/bots/${encodeURIComponent(botId)}`,
    { ...Object.fromEntries(params), ...view },
    { replaceState },
  );
}
