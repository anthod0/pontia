import { error } from "@sveltejs/kit";

export function load() {
  if (import.meta.env.VITE_DASHBOARD_MODE !== "public") error(404);
}
