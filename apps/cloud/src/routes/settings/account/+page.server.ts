import { fail, redirect, type RequestEvent } from "@sveltejs/kit";
import { and, asc, eq, sql } from "drizzle-orm";
import { currentLogin, environment } from "$lib/server/auth/http";
import { database } from "@pontia/cloud-db";
import { m } from "$lib/paraglide/messages";
import { localizeHref } from "$lib/paraglide/runtime";
import { accounts, authSessions, devices, users } from "@pontia/cloud-db/schema";
import type { Actions, PageServerLoad } from "./$types";

async function authenticated(event: RequestEvent) {
  const login = await currentLogin(event);
  if (!login) return null;
  return { login, db: database(environment(event).DB) };
}

export const load: PageServerLoad = async (event) => {
  const authentication = await authenticated(event);
  if (!authentication) redirect(303, localizeHref("/login"));
  const { login, db } = authentication;
  const [profile, linked, registeredDevice] = await Promise.all([
    db
      .select({
        displayName: users.displayName,
        avatarUrl: users.avatarUrl,
        createdAt: users.createdAt,
      })
      .from(users)
      .where(eq(users.id, login.user_id))
      .get(),
    db
      .select({
        id: accounts.id,
        provider: accounts.provider,
        email: accounts.email,
        emailVerified: accounts.emailVerified,
      })
      .from(accounts)
      .where(eq(accounts.userId, login.user_id))
      .orderBy(asc(accounts.provider)),
    db
      .select({ id: devices.id })
      .from(devices)
      .where(eq(devices.userId, login.user_id))
      .limit(1)
      .get(),
  ]);
  if (!profile) redirect(303, localizeHref("/login"));
  return {
    profile,
    accounts: linked,
    hasDevices: registeredDevice !== undefined,
    error: event.url.searchParams.get("error"),
  };
};

function formText(data: FormData, name: string) {
  const value = data.get(name);
  return typeof value === "string" ? value : null;
}

export const actions: Actions = {
  unlinkProvider: async (event) => {
    const authentication = await authenticated(event);
    if (!authentication) return fail(401, { error: m.account_error_sign_in() });
    const provider = formText(await event.request.formData(), "provider");
    if (provider !== "google" && provider !== "github") {
      return fail(400, { error: m.account_error_select() });
    }
    const userId = authentication.login.user_id;
    const canUnlink = sql`EXISTS (
      SELECT 1 FROM ${accounts} other
      WHERE other.user_id = ${userId}
        AND other.provider <> ${provider}
    )`;
    const [revoked, removed] = await authentication.db.batch([
      authentication.db
        .delete(authSessions)
        .where(
          and(
            eq(authSessions.userId, userId),
            sql`${authSessions.accountId} IN (
              SELECT id FROM ${accounts}
              WHERE user_id = ${userId} AND provider = ${provider}
            )`,
            canUnlink,
          ),
        )
        .returning({ id: authSessions.id }),
      authentication.db
        .delete(accounts)
        .where(and(eq(accounts.userId, userId), eq(accounts.provider, provider), canUnlink))
        .returning({ id: accounts.id }),
    ]);
    if (removed.length !== 1) {
      return fail(409, { error: m.account_error_last_method() });
    }
    return { success: "provider_unlinked", revokedSessions: revoked.length };
  },
};
