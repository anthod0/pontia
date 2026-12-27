import { translate as defaultTranslate, type Translator } from "$lib/i18n";
import { clientSessionLabel } from "../../clients";
import { contextUsageSummary } from "$lib/contextUsage";
import type { SessionView, WorkspaceGitStatusView, WorkspaceView } from "../../api/types";

export type SessionMetadataItem = {
  key: string;
  label: string;
  value: string;
  title: string;
};

export function workspaceTitle(workspace: WorkspaceView): string {
  return workspace.name ?? workspace.display_path ?? workspace.workspace_id;
}

function sessionContextUsageLabel(
  session: SessionView,
  translate: Translator = defaultTranslate,
): string | null {
  if ((session.capabilities?.context_usage ?? "unsupported") === "unsupported") return null;
  const summary = session.context_usage
    ? contextUsageSummary(
        session.context_usage,
        { includeConfidence: false, includeLabel: false },
        translate,
      )
    : translate("context.waitingShort");
  return summary;
}

function sessionHandleTitle(session: SessionView): string | null {
  const handle = session.handle?.trim();
  return handle || null;
}

function sessionWorkspace(session: SessionView, workspaces: WorkspaceView[]): WorkspaceView | null {
  if (!session.workspace_id) return null;
  return workspaces.find((workspace) => workspace.workspace_id === session.workspace_id) ?? null;
}

function sessionWorkspaceTitle(
  session: SessionView,
  workspaces: WorkspaceView[],
  translate: Translator = defaultTranslate,
): string {
  const workspace = sessionWorkspace(session, workspaces);
  return (
    workspace?.name ??
    workspace?.display_path ??
    session.workspace ??
    session.workspace_id ??
    translate("workspaces.noWorkspace")
  );
}

function sessionWorkspacePath(
  session: SessionView,
  workspaces: WorkspaceView[],
  translate: Translator = defaultTranslate,
): string {
  const workspace = sessionWorkspace(session, workspaces);
  return (
    workspace?.canonical_path ??
    workspace?.display_path ??
    session.workspace ??
    session.workspace_id ??
    translate("workspaces.noWorkspace")
  );
}

function isOutsideGitRepository(status: WorkspaceGitStatusView | undefined): boolean {
  return status?.state === "observed" && status.repo_root === null;
}

function gitStatusLabel(
  status: WorkspaceGitStatusView | undefined,
  translate: Translator = defaultTranslate,
): string {
  if (!status || status.state === "unknown") return translate("git.unknown");
  if (status.state === "error") return translate("git.error");
  return status.clean ? translate("git.clean") : translate("git.dirty");
}

export function gitBranchLabel(
  status: WorkspaceGitStatusView | undefined,
  translate: Translator = defaultTranslate,
): string {
  return status?.branch ?? translate("git.noBranch");
}

export function hasGitChangeCounts(status: WorkspaceGitStatusView | undefined): boolean {
  return (
    !!status &&
    (status.staged_count > 0 ||
      status.unstaged_count > 0 ||
      status.untracked_count > 0 ||
      status.conflicted_count > 0 ||
      status.ahead > 0 ||
      status.behind > 0)
  );
}

function gitStatusAriaLabel(
  status: WorkspaceGitStatusView | undefined,
  translate: Translator = defaultTranslate,
): string {
  if (isOutsideGitRepository(status)) return translate("git.noBranch");
  return translate("git.status", {
    branch: gitBranchLabel(status, translate),
    status: gitStatusLabel(status, translate),
  });
}

function gitStatusTitle(
  session: SessionView,
  status: WorkspaceGitStatusView | undefined,
  gitStatusErrors: Record<string, string | null | undefined>,
  translate: Translator = defaultTranslate,
): string {
  const error = session.workspace_id ? gitStatusErrors[session.workspace_id] : null;
  return status?.failure ?? error ?? gitStatusAriaLabel(status, translate);
}

export function sessionMetadataItems(
  session: SessionView,
  workspaces: WorkspaceView[],
  gitStatus: WorkspaceGitStatusView | undefined,
  gitStatusErrors: Record<string, string | null | undefined>,
  translate: Translator = defaultTranslate,
): SessionMetadataItem[] {
  const items: SessionMetadataItem[] = [
    {
      key: "workspace",
      label: translate("workspace.title"),
      value: sessionWorkspaceTitle(session, workspaces, translate),
      title: sessionWorkspacePath(session, workspaces, translate),
    },
    {
      key: "client",
      label: translate("clients.client"),
      value: clientSessionLabel(session),
      title: clientSessionLabel(session),
    },
  ];
  if (session.model) {
    const model = session.reasoning_effort
      ? `${session.model} · ${session.reasoning_effort}`
      : session.model;
    items.push({ key: "model", label: translate("model.title"), value: model, title: model });
  }
  if (gitStatus)
    items.push({
      key: "git",
      label: "Git",
      value: isOutsideGitRepository(gitStatus)
        ? translate("git.noBranch")
        : `${gitBranchLabel(gitStatus, translate)} · ${gitStatusLabel(gitStatus, translate)}`,
      title: gitStatusTitle(session, gitStatus, gitStatusErrors, translate),
    });
  const contextUsageLabel = sessionContextUsageLabel(session, translate);
  if (contextUsageLabel)
    items.push({
      key: "context",
      label: translate("context.label"),
      value: contextUsageLabel,
      title: translate("context.usage", { usage: contextUsageLabel }),
    });
  const handleTitle = sessionHandleTitle(session);
  if (handleTitle)
    items.push({
      key: "handle",
      label: translate("chat.handle"),
      value: handleTitle,
      title: handleTitle,
    });
  return items;
}

export function sessionMetadataSummary(
  items: SessionMetadataItem[],
  translate: Translator = defaultTranslate,
): string {
  if (!items.length) return translate("chat.details");
  return items.map((item) => item.value).join(" · ");
}
