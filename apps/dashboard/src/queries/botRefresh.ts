import type { Query, QueryClient, QueryFilters } from "@tanstack/svelte-query";

const pending = new WeakMap<Query, Promise<void>>();

export function refreshBotQueries(client: QueryClient, filters: QueryFilters) {
  const queries = client.getQueryCache().findAll(filters);
  return Promise.all(
    queries.map((query) => {
      const queued = pending.get(query);
      if (queued) return queued;
      const refresh = refreshAfterBurst(client, query);
      pending.set(query, refresh);
      return refresh;
    }),
  );
}

async function refreshAfterBurst(client: QueryClient, query: Query) {
  await new Promise((resolve) => setTimeout(resolve, 50));
  // A request that predates the last event may return stale data. Wait for
  // it even if it started during the burst, then take one trailing snapshot.
  while (query.state.fetchStatus === "fetching" && query.promise) {
    const request = query.promise;
    await request.catch(() => {});
    if (query.promise === request) break;
  }
  pending.delete(query);
  if (client.getQueryCache().get(query.queryHash) !== query) return;
  await client.invalidateQueries(
    { queryKey: query.queryKey, exact: true },
    { cancelRefetch: false },
  );
}
