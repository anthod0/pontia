import { redirect } from "@sveltejs/kit";
import { dashboardPath } from "$lib/dashboardRoutes";
import type { PageLoad } from "./$types";

export const load: PageLoad = ({ url }) => {
  redirect(307, dashboardPath("/apps", url.pathname) + url.search);
};
