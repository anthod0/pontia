import { query, type Query } from "@anthropic-ai/claude-agent-sdk";
import { Input } from "./input.js";

const method = "usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET";
type UsageQuery = Pick<Query, "close" | "accountInfo"> & Partial<Pick<Query, typeof method>>;
type CreateQuery = (args: Parameters<typeof query>[0]) => UsageQuery;

function failure(error: unknown) {
  const message = error instanceof Error ? error.message : "";
  // SDK control requests can carry the upstream HTTP status only in their message.
  const status =
    typeof error === "object" && error !== null && "status" in error
      ? error.status
      : Number(
          /\b(?:HTTP(?: error)?|status(?: code)?|API Error)[: ]+(401|429)\b/i.exec(message)?.[1],
        );
  if (status === 429 || /\b429 Too Many Requests\b/i.test(message))
    return { error: "rate_limited" };
  if (status === 401 || /\b(?:not logged in|unauthenticated|401 unauthorized)\b/i.test(message))
    return { error: "unauthenticated" };
  return { error: "unavailable" };
}

export async function usage(cwd: string, createQuery: CreateQuery = query) {
  const input = new Input();
  let execution: UsageQuery | undefined;
  try {
    execution = createQuery({
      prompt: input,
      options: { cwd, persistSession: false, settingSources: ["user"], stderr: () => {} },
    });
    if (typeof execution[method] !== "function") return { error: "unsupported" };
    const { rate_limits_available, rate_limits, subscription_type } = await execution[method]({
      skipBehaviors: true,
    });
    if (!rate_limits_available) {
      const account = await execution.accountInfo();
      if (
        account.apiProvider === "firstParty" &&
        !account.email &&
        !account.subscriptionType &&
        (!account.tokenSource || account.tokenSource === "none") &&
        (!account.apiKeySource || account.apiKeySource === "none")
      )
        return { error: "unauthenticated" };
    }
    return { rate_limits_available, rate_limits, subscription_type };
  } catch (error) {
    return failure(error);
  } finally {
    input.end();
    execution?.close();
  }
}
