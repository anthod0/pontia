import { PersistedState } from "$lib/storage";

/** Whether sidebar topic trees list every open topic instead of the first few. */
export const allSidebarTopics = new PersistedState("pontia.sidebarAllTopics", false, {
  parse: (value) => value === "true",
  stringify: String,
});
