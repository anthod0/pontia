import { page } from "$app/state";
import { navigate } from "$lib/navigation";

export function botTopicView(params: URLSearchParams) {
  const topic = params.get("topic");
  return {
    mode: topic ? "detail" : "stream",
    topic,
    message: params.get("message"),
  } as const;
}

export function openBotView(
  botId: string,
  view: { topic?: string; message?: string } = {},
  replaceState = false,
) {
  const params = new URLSearchParams(
    page.url.pathname.endsWith(`/bots/${encodeURIComponent(botId)}`) ? page.url.search : "",
  );
  if (params.get("topic") !== (view.topic ?? null)) params.delete("workflow");
  for (const key of ["topic", "message"]) params.delete(key);
  return navigate(
    `/bots/${encodeURIComponent(botId)}`,
    { ...Object.fromEntries(params), ...view },
    { replaceState },
  );
}
