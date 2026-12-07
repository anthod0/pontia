import { page } from "$app/state";
import { navigate } from "$lib/navigation";

export function botTopicView(params: URLSearchParams) {
  const topic = params.get("topic");
  return {
    mode: topic ? "detail" : params.get("view") === "topics" ? "list" : "stream",
    topic,
    filter: params.get("filter") === "todo" ? ("todo" as const) : ("all" as const),
    message: params.get("message"),
  };
}

export function openBotView(
  botId: string,
  view: { topic?: string; view?: "topics"; filter?: "todo"; message?: string } = {},
  replaceState = false,
) {
  const params = new URLSearchParams(
    page.url.pathname.endsWith(`/bots/${encodeURIComponent(botId)}`) ? page.url.search : "",
  );
  for (const key of ["topic", "view", "filter", "message"]) params.delete(key);
  return navigate(
    `/bots/${encodeURIComponent(botId)}`,
    { ...Object.fromEntries(params), ...view },
    { replaceState },
  );
}
