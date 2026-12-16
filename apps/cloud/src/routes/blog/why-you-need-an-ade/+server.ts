import { redirect } from "@sveltejs/kit";
import { localizeHref } from "$lib/paraglide/runtime";
import type { RequestHandler } from "./$types";

export const prerender = false;

export const GET: RequestHandler = ({ locals }) =>
  redirect(
    301,
    localizeHref("/blog/parallel-coding-agents-solo-rust-ts-monorepo", { locale: locals.locale }),
  );
