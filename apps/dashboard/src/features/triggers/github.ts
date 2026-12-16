import type { GithubManifest, GithubInput } from "../../api/triggers";

export const githubKey = (device: string) => "github-trigger:" + device;
export interface GithubDraft {
  input: GithubInput;
  edit?: string;
  custom: boolean;
}
export function githubReturn(key: string) {
  const url = new URL(location.href);
  const q = url.searchParams;
  const creating = q.get("github_callback") === "1";
  if (!creating && q.get("github_installed") !== "1") return;
  const callback = creating
    ? { code: q.get("code") ?? "", state: q.get("state") ?? "" }
    : undefined;
  const app = q.get("app");
  for (const field of [
    "github_callback",
    "code",
    "state",
    "github_installed",
    "app",
    "installation_id",
    "setup_action",
  ])
    q.delete(field);
  history.replaceState(history.state, "", url);
  const serialized = sessionStorage.getItem(key);
  sessionStorage.removeItem(key);
  const draft: GithubDraft | undefined = serialized ? JSON.parse(serialized) : undefined;
  return { callback, app, draft };
}

export function postManifest(session: GithubManifest) {
  const form = document.createElement("form");
  form.method = "POST";
  form.action = session.action_url;
  const input = document.createElement("input");
  input.type = "hidden";
  input.name = "manifest";
  input.value = JSON.stringify(session.manifest);
  form.append(input);
  document.body.append(form);
  try {
    form.submit();
  } finally {
    form.remove();
  }
}

const issueActions = [
  "opened",
  "edited",
  "closed",
  "reopened",
  "assigned",
  "unassigned",
  "labeled",
  "unlabeled",
  "milestoned",
  "demilestoned",
  "locked",
  "unlocked",
];
export const eventActions: Record<string, string[]> = {
  issues: [...issueActions, "deleted", "transferred", "pinned", "unpinned", "typed", "untyped"],
  pull_request: [
    ...issueActions,
    "merged",
    "synchronize",
    "ready_for_review",
    "converted_to_draft",
    "review_requested",
    "review_request_removed",
    "auto_merge_enabled",
    "auto_merge_disabled",
    "enqueued",
    "dequeued",
  ],
  workflow_run: ["requested", "in_progress", "completed"],
  release: ["published", "unpublished", "created", "edited", "deleted", "prereleased", "released"],
  push: [],
  issue_comment: ["created", "edited", "deleted"],
  pull_request_review: ["submitted", "edited", "dismissed"],
};
export const conclusions = [
  "failure",
  "timed_out",
  "success",
  "cancelled",
  "skipped",
  "neutral",
  "action_required",
  "stale",
  "startup_failure",
];
export const scenarios = {
  workflow_run: "completed",
  issues: "opened",
  pull_request: "opened",
  release: "published",
};
export function toggle(values: string[] = [], item: string) {
  return values.includes(item) ? values.filter((v) => v !== item) : [...values, item];
}
