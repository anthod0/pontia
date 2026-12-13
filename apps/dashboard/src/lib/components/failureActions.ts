import type { FailureInfo } from "../../api/types";

export const failureDot =
  "size-1.5 shrink-0 rounded-full bg-[color-mix(in_srgb,var(--destructive)_70%,var(--muted-foreground))] dark:bg-[color-mix(in_srgb,var(--destructive)_62%,var(--muted-foreground))]";
export const failureCount = "font-mono text-[11px] whitespace-nowrap text-muted-foreground";

export const recoveryClass =
  "rounded-full text-primary hover:text-primary [.mobile-shell_&]:min-h-0! [.mobile-shell_&]:relative [.mobile-shell_&]:h-[34px] [.mobile-shell_&]:text-13 [.mobile-shell_&]:after:absolute [.mobile-shell_&]:after:-inset-y-[6px] [.mobile-shell_&]:after:inset-x-0";

export function failureActions(
  failure: FailureInfo,
  callbacks: {
    retry?: () => Promise<void>;
    login?: () => Promise<void>;
    model?: () => void;
  },
  startup = false,
) {
  const modelFailure = failure.category === "model" || failure.category === "quota";
  const retry = startup || failure.retryable || !modelFailure ? callbacks.retry : undefined;
  const login = failure.category === "auth" ? callbacks.login : undefined;
  const model = modelFailure ? callbacks.model : undefined;
  const primary = startup && retry ? retry : (login ?? model ?? retry);
  return { login, model, retry, primary };
}
