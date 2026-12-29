import "../shallowRouting";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import type {
  GitBranchesView,
  GitChangesView,
  GitCommitSummary,
  GitCommitView,
  GitDiffView,
  WorkspaceGitStatusView,
  WorkspaceView,
} from "../../src/api/types";
import type { SessionPanel } from "../../src/components/chat/sessionPanel/sessionPanelContext.svelte";
import SessionPanelHarness from "./SessionPanelHarness.svelte";

const changes: GitChangesView = {
  repo_root: "/repo",
  total: 5,
  truncated: false,
  files: [
    {
      path: "src/conflict.ts",
      group: "conflicted",
      status: "U",
      additions: null,
      deletions: null,
      binary: false,
    },
    { path: "src/lib.rs", group: "staged", status: "M", additions: 3, deletions: 1, binary: false },
    {
      path: "docs/new.md",
      orig_path: "docs/old.md",
      group: "staged",
      status: "R",
      additions: 0,
      deletions: 0,
      binary: false,
    },
    {
      path: "logo.png",
      group: "unstaged",
      status: "M",
      additions: null,
      deletions: null,
      binary: true,
    },
    {
      path: "scratch/",
      group: "untracked",
      status: "?",
      additions: null,
      deletions: null,
      binary: false,
    },
  ],
};

const sha = (n: number) => String(n).repeat(40);

const branches: GitBranchesView = {
  head: "refs/heads/main",
  branches: [
    { name: "main", ref: "refs/heads/main", remote: false, current: true },
    { name: "origin/feature", ref: "refs/remotes/origin/feature", remote: true, current: false },
  ],
};

const summary = (n: number, subject: string): GitCommitSummary => ({
  sha: sha(n),
  parents: [sha(n + 1)],
  author_name: "Ada",
  authored_at: "2026-11-20T00:00:00Z",
  subject,
});

const commit: GitCommitView = {
  ...summary(9, "feature commit"),
  author_email: "ada@example.com",
  committer_name: "Ada",
  committed_at: "2026-11-20T00:00:00Z",
  body: "Explains the change.",
  total: 2,
  truncated: false,
  files: [
    { path: "src/lib.rs", status: "M", additions: 3, deletions: 1, binary: false },
    {
      path: "docs/new.md",
      orig_path: "docs/old.md",
      status: "R",
      additions: 0,
      deletions: 0,
      binary: false,
    },
  ],
};

const diff: GitDiffView = {
  path: "src/lib.rs",
  group: "staged",
  binary: false,
  truncated: false,
  hunks: [
    {
      header: "@@ -1,2 +1,2 @@",
      lines: [
        { kind: "context", old: 1, new: 1, text: "fn a() {}" },
        { kind: "delete", old: 2, new: null, text: "fn old() {}" },
        { kind: "add", old: null, new: 2, text: "fn new() {}" },
      ],
    },
  ],
};

const workspace: WorkspaceView = {
  availability: { status: "available", root_id: "root-1", path: "pontia" },
  workspace_id: "workspace-1",
  name: "pontia",
  canonical_path: "/repo/pontia",
  display_path: "~/repo/pontia",
  state: "active",
  metadata: {},
  created_at: "2026-11-20T00:00:00Z",
  updated_at: "2026-11-20T00:00:00Z",
  last_used_at: null,
};

let wide = true;

beforeEach(() => {
  vi.spyOn(testDevice.fileApi, "inspectPath").mockResolvedValue({
    kind: "file",
    media_type: "application/octet-stream",
    binary: false,
  });
  localStorage.clear();
  testDevice.recentPreviews.current = [];
  wide = true;
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query === (wide ? "(min-width: 1024px)" : "(max-width: 1023px)"),
    addEventListener() {},
    removeEventListener() {},
  }));
  vi.spyOn(testDevice.api, "listWorkspaces").mockResolvedValue([workspace]);
  vi.spyOn(testDevice.api, "getWorkspaceGitChanges").mockResolvedValue(changes);
  vi.spyOn(testDevice.api, "getWorkspaceGitDiff").mockResolvedValue(diff);
  vi.spyOn(testDevice.api, "getWorkspaceGitBranches").mockResolvedValue(branches);
  vi.spyOn(testDevice.api, "getWorkspaceGitCommits").mockImplementation(async (_, ref, skip) =>
    ref === "refs/heads/main"
      ? { commits: [summary(1, "add history view"), summary(2, "fix list")], has_more: true }
      : ref === sha(1) && skip === 2
        ? { commits: [summary(3, "older work")], has_more: false }
        : { commits: [summary(9, "feature commit")], has_more: false },
  );
  vi.spyOn(testDevice.api, "getWorkspaceGitCommit").mockResolvedValue(commit);
  vi.spyOn(testDevice.api, "getWorkspaceGitCommitDiff").mockResolvedValue({
    sha: sha(9),
    path: "src/lib.rs",
    binary: false,
    truncated: false,
    hunks: diff.hunks,
  });
  vi.spyOn(testDevice.fileApi, "pathFileContent").mockImplementation(
    async (_session, path) => new Response(`# ${path.slice(path.lastIndexOf("/") + 1, -3)}\n`),
  );
});

afterEach(() => {
  cleanup();
  testDevice.queryClient.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const sidebarButton = () => screen.getByRole("button", { name: "Sidebar" });
const sidePanel = () => screen.getByRole("complementary", { name: "Sidebar" });

async function openTab(name: "Artifacts" | "Preview" | "Git") {
  await fireEvent.click(sidebarButton());
  const panel = sidePanel();
  await fireEvent.click(within(panel).getByRole("tab", { name }));
  return panel;
}

test("the sidebar button opens the panel on Artifacts and shows no change count", async () => {
  render(SessionPanelHarness);
  const button = sidebarButton();
  expect(button).toHaveAttribute("aria-pressed", "false");
  expect(button.textContent?.trim()).toBe("");
  expect(screen.queryByRole("complementary")).toBeNull();

  button.focus();
  await fireEvent.click(button);
  const panel = sidePanel();
  expect(button).toHaveAttribute("aria-pressed", "true");
  expect(within(panel).getByRole("tab", { name: "Artifacts" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(within(panel).getByText("No recently opened artifacts")).toBeVisible();
  // Changes are read only once the Git tab shows.
  expect(testDevice.api.getWorkspaceGitChanges).not.toHaveBeenCalled();

  await fireEvent.click(within(panel).getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("complementary")).toBeNull();
  expect(button).toHaveFocus();
});

test("reopens cached Git history without synchronously measuring each commit row", async () => {
  render(SessionPanelHarness);
  const first = within(await openTab("Git"));
  await first.findByRole("button", { name: /add history view/ });
  await fireEvent.click(first.getByRole("button", { name: "Close" }));

  const rowReads: Element[] = [];
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (this: Element) {
    if (this.closest("[data-git-section=history]")) rowReads.push(this);
    return 0;
  });
  await fireEvent.click(sidebarButton());
  await within(sidePanel()).findByRole("button", { name: /add history view/ });
  expect(rowReads).toHaveLength(0);
});

test("reopening Git mounts file actions on demand and exposes them to keyboard users", async () => {
  render(SessionPanelHarness);
  const first = within(await openTab("Git"));
  await first.findByRole("button", { name: "Staged: src/lib.rs" });
  await fireEvent.click(first.getByRole("button", { name: "Close" }));
  await fireEvent.click(sidebarButton());

  const panel = within(sidePanel());
  const file = await panel.findByRole("button", { name: "Staged: src/lib.rs" });
  const action = { name: "Unstage: src/lib.rs" };
  expect(panel.queryByRole("button", action)).toBeNull();
  file.focus();
  expect(await panel.findByRole("button", action)).toBeEnabled();
  expect(panel.queryByRole("button", { name: "Unstage: docs/new.md" })).toBeNull();
});

test("restores the splitter on restore and after closing an expanded panel", async () => {
  render(SessionPanelHarness);
  const panel = within(await openTab("Artifacts"));
  const expand = () => fireEvent.click(panel.getByRole("button", { name: "Expand panel" }));
  await expand();
  expect(panel.queryByRole("separator")).toBeNull();
  await fireEvent.click(panel.getByRole("button", { name: "Restore split view" }));
  expect(panel.getByRole("separator")).toBeVisible();
  await expand();
  await fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await fireEvent.click(sidebarButton());
  expect(within(sidePanel()).getByRole("separator")).toBeVisible();
});

test("returns to the latest localhost page after switching tabs and reopening the sidebar", async () => {
  let panel!: SessionPanel;
  render(SessionPanelHarness, { onpanel: (value) => (panel = value) });
  const url = "http://localhost:4173/report?q=1#total";
  panel.openPreview({ port: 4173, redirect: "/report?q=1#total", rawHref: url });
  expect(await screen.findByTitle("Open preview")).toHaveAttribute("src", url);

  const address = screen.getByRole("textbox", { name: "Preview address" });
  await fireEvent.input(address, { target: { value: "/latest" } });
  await fireEvent.submit(address.closest("form")!);
  expect(new URLSearchParams(location.search).get("preview")).toBe("http://localhost:4173/latest");
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  await fireEvent.click(sidebarButton());
  await fireEvent.click(sidebarButton());
  await fireEvent.click(screen.getByRole("tab", { name: "Preview" }));
  expect(await screen.findByTitle("Open preview")).toHaveAttribute(
    "src",
    "http://localhost:4173/latest",
  );
});

test("lists recently opened localhost pages after closing a preview and after a reload", async () => {
  let panel!: SessionPanel;
  const first = render(SessionPanelHarness, { onpanel: (value) => (panel = value) });
  const url = "http://localhost:4173/report?q=1#total";
  panel.openPreview({ port: 4173, redirect: "/report?q=1#total", rawHref: url });
  expect(await screen.findByTitle("Open preview")).toHaveAttribute("src", url);

  await fireEvent.click(screen.getByRole("button", { name: "Close preview" }));
  const list = screen.getByRole("region", { name: "Recently opened" });
  expect(within(list).getByRole("button", { name: `Preview ${url}` })).toBeVisible();

  first.unmount();
  render(SessionPanelHarness);
  expect(within(sidePanel()).getByRole("tab", { name: "Preview" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await fireEvent.click(screen.getByRole("button", { name: `Preview ${url}` }));
  expect(await screen.findByTitle("Open preview")).toHaveAttribute("src", url);
});

test("lists changes and history together with unstaged files combined", async () => {
  render(SessionPanelHarness);
  const panel = await openTab("Git");

  await within(panel).findByText("lib.rs");
  await within(panel).findByRole("combobox", { name: "Branch to show: main" });
  await within(panel).findByRole("button", { name: /add history view/ });

  const lib = within(panel).getByRole("button", { name: "Staged: src/lib.rs" });
  expect(lib.textContent).toContain("+3");
  expect(lib.textContent).toContain("−1");
  expect(within(panel).getByRole("button", { name: "Staged: docs/new.md" }).title).toBe(
    "docs/old.md → docs/new.md",
  );
  expect(within(panel).getByRole("button", { name: "Unstaged: logo.png" }).textContent).toContain(
    "Binary",
  );
  expect(within(panel).getByRole("button", { name: "Conflicted: src/conflict.ts" })).toBeVisible();
  expect(within(panel).getByRole("button", { name: "Unstaged: scratch/" })).toBeDisabled();
});

test("opens a file diff in the Git tab and returns to the list", async () => {
  render(SessionPanelHarness);
  const panel = await openTab("Git");

  await fireEvent.click(await within(panel).findByRole("button", { name: "Staged: src/lib.rs" }));

  await waitFor(() =>
    expect(panel.querySelector("[data-git-diff]")?.textContent).toContain("fn new() {}"),
  );
  expect(testDevice.api.getWorkspaceGitDiff).toHaveBeenCalledWith(
    "workspace-1",
    { path: "src/lib.rs", orig_path: undefined, group: "staged" },
    expect.anything(),
  );
  expect(within(panel).getByText("@@ -1,2 +1,2 @@")).toBeTruthy();

  // Esc leaves the diff, and on the list it leaves the side panel open.
  await fireEvent.keyDown(panel, { key: "Escape" });
  await waitFor(() =>
    expect(within(panel).getByRole("button", { name: "Staged: src/lib.rs" })).toBe(
      document.activeElement,
    ),
  );
  await fireEvent.keyDown(panel, { key: "Escape" });
  expect(sidePanel()).toBeInTheDocument();
});

test("local file links open in the Artifacts tab, which lists them again after a reload", async () => {
  const first = render(SessionPanelHarness);
  await openTab("Git");

  await fireEvent.click(screen.getByRole("link", { name: "Preview notes.md" }));
  const panel = sidePanel();
  expect(within(panel).getByRole("tab", { name: "Artifacts" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await within(panel).findByRole("heading", { name: "notes" });
  await fireEvent.click(within(panel).getByRole("button", { name: "Close file" }));

  first.unmount();
  const second = render(SessionPanelHarness);
  const list = await within(sidePanel()).findByRole("region", { name: "Recently opened" });
  await fireEvent.click(within(list).getByRole("button", { name: "Preview notes.md" }));
  await within(sidePanel()).findByRole("heading", { name: "notes" });

  // Another Session on the same panel closes the file and lists only its own files.
  history.pushState({}, "", "/chat/session-2?panel=files");
  dispatchEvent(new PopStateEvent("popstate"));
  await second.rerender({ sessionId: "session-2" });
  expect(await within(sidePanel()).findByText("No recently opened artifacts")).toBeVisible();
  await second.rerender({ sessionId: "session-1" });
  expect(await within(sidePanel()).findByRole("region", { name: "Recently opened" })).toBeVisible();
});

test("resizes the panel with the keyboard and remembers the width", async () => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
    this: HTMLElement,
  ) {
    return { width: this.classList.contains("file-preview-layout") ? 1200 : 400 } as DOMRect;
  });
  render(SessionPanelHarness);
  await fireEvent.click(sidebarButton());
  const handle = within(sidePanel()).getByRole("separator", { name: "Resize preview" });
  await fireEvent.keyDown(handle, { key: "ArrowLeft" });
  expect(localStorage.getItem("pontia.filePreviewWidth")).toBe("432");
  expect(handle).toHaveAttribute("aria-valuenow", "432");
  await fireEvent.dblClick(handle);
  expect(localStorage.getItem("pontia.filePreviewWidth")).toBeNull();
});

test("on wide screens the URL keeps the panel open on its tab without adding history", async () => {
  const entries = history.length;
  const first = render(SessionPanelHarness);
  await openTab("Git");
  expect(location.search).toBe("?panel=git");
  expect(history.length).toBe(entries);
  await fireEvent.click(await within(sidePanel()).findByRole("button", { name: /Changes 5/ }));
  first.unmount();

  // A reload of the same URL reopens the panel on its tab.
  render(SessionPanelHarness);
  expect(within(sidePanel()).getByRole("tab", { name: "Git" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(await within(sidePanel()).findByRole("button", { name: /Changes 5/ })).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await fireEvent.click(within(sidePanel()).getByRole("button", { name: "Close" }));
  expect(location.search).toBe("");
  expect(history.length).toBe(entries);
});

test("a session URL without the panel shows it closed", async () => {
  const view = render(SessionPanelHarness);
  await openTab("Git");
  // Going to another session's URL does not carry the panel along.
  history.pushState({}, "", location.pathname);
  dispatchEvent(new PopStateEvent("popstate"));
  await view.rerender({ sessionId: "session-2" });
  await waitFor(() => expect(screen.queryByRole("complementary")).toBeNull());
  expect(sidebarButton()).toHaveAttribute("aria-pressed", "false");
  // The panel reopens on the tab last used.
  await fireEvent.click(sidebarButton());
  expect(location.search).toBe("?panel=git");
});

test("switching to a Session with an unknown panel keeps the panel closed and preserves the incoming URL", () => {
  const search = "?custom=x%20y&panel=unknown&workspace=one&context";
  history.replaceState({ deviceSwitch: true }, "", search);
  dispatchEvent(new PopStateEvent("popstate"));
  render(SessionPanelHarness);
  expect(sidebarButton()).toHaveAttribute("aria-pressed", "false");
  expect(screen.queryByRole("complementary")).toBeNull();
  expect(location.search).toBe(search);
});

test("phone history traverses the panel without leaving the session", async () => {
  wide = false;
  render(SessionPanelHarness);
  expect(screen.queryByRole("dialog")).toBeNull();
  sidebarButton().focus();
  const url = location.href;
  await fireEvent.click(sidebarButton());
  const dialog = await screen.findByRole("dialog", { name: "Sidebar" });
  expect(location.search).toBe("?panel=files");
  expect(within(dialog).queryByRole("button", { name: "Expand panel" })).toBeNull();
  history.back();
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(location.href).toBe(url);
  await waitFor(() => expect(sidebarButton()).toHaveFocus());
  history.forward();
  const restored = await screen.findByRole("dialog", { name: "Sidebar" });
  await fireEvent.click(within(restored).getByRole("button", { name: "Close" }));
  await waitFor(() => expect(restored).not.toBeInTheDocument());
  expect(location.href).toBe(url);
});

test("toggling Git opens the Git tab, then closes the panel", async () => {
  let panel: SessionPanel | undefined;
  render(SessionPanelHarness, { onpanel: (value: SessionPanel) => (panel = value) });
  panel!.toggleGit();
  const aside = await screen.findByRole("complementary", { name: "Sidebar" });
  expect(within(aside).getByRole("tab", { name: "Git" })).toHaveAttribute("aria-selected", "true");
  await waitFor(() => expect(aside).toBe(document.activeElement));
  panel!.toggleGit();
  await waitFor(() => expect(screen.queryByRole("complementary")).toBeNull());
});

test("before the first commit, still offers the other branches", async () => {
  vi.mocked(testDevice.api.getWorkspaceGitBranches).mockResolvedValue({
    head: null,
    branches: [{ name: "main", ref: "refs/heads/main", remote: false, current: false }],
  });
  render(SessionPanelHarness);
  const panel = await openTab("Git");
  expect(await within(panel).findByText("No commits yet")).toBeVisible();
  expect(testDevice.api.getWorkspaceGitCommits).not.toHaveBeenCalled();

  const picker = within(panel).getByRole("combobox", { name: "Branch to show: No branch" });
  await fireEvent.keyDown(picker, { key: "ArrowDown" });
  await screen.findByRole("option", { name: /main/ });
  await fireEvent.keyDown(picker, { key: "Enter" });
  await within(panel).findByRole("button", { name: /add history view/ });
});

test("shows a message for a Workspace outside a Git repository", async () => {
  vi.mocked(testDevice.api.getWorkspaceGitChanges).mockResolvedValue({
    repo_root: null,
    files: [],
    total: 0,
    truncated: false,
  });
  let sessionPanel: SessionPanel | undefined;
  render(SessionPanelHarness, { onpanel: (value: SessionPanel) => (sessionPanel = value) });
  sessionPanel!.git.diff = { path: "src/lib.rs", group: "staged" };
  await openTab("Git");
  expect(await screen.findByText("Not a Git repository")).toBeVisible();
  expect(testDevice.api.getWorkspaceGitBranches).not.toHaveBeenCalled();
  expect(testDevice.api.getWorkspaceGitDiff).not.toHaveBeenCalled();
});

test("shows a message for a Session without a Workspace", async () => {
  render(SessionPanelHarness, { workspaceId: null });
  await openTab("Git");
  expect(await screen.findByText("No workspace")).toBeTruthy();
  expect(testDevice.api.getWorkspaceGitChanges).not.toHaveBeenCalled();
});

test("keeps what the Git tab opened when the same Workspace attaches again", () => {
  let panel: SessionPanel | undefined;
  render(SessionPanelHarness, { onpanel: (value: SessionPanel) => (panel = value) });
  panel!.git.diff = { path: "src/lib.rs", group: "staged" };
  panel!.git.historyOpen = false;
  panel!.git.chooseRef("refs/heads/feature");
  panel!.git.openCommit(sha(1));

  // A session switch detaches the page while it loads, then attaches the same Workspace.
  const source = { device: testDevice, sessionId: "session-2", workspaceId: "workspace-1" };
  panel!.attach(source)();
  panel!.attach(source);
  expect(panel!.git.diff).toEqual({ path: "src/lib.rs", group: "staged" });
  expect(panel!.git.commit).toBe(sha(1));

  // Another Workspace forgets the branch, commit, diff, and section state.
  panel!.attach({ ...source, workspaceId: "workspace-2" });
  expect(panel!.git.diff).toBeNull();
  expect(panel!.git.ref).toBeNull();
  expect(panel!.git.commit).toBeNull();
  expect(panel!.git.historyOpen).toBe(true);
});

test("opens history when the changes request fails", async () => {
  vi.mocked(testDevice.api.getWorkspaceGitChanges).mockRejectedValue(
    new Error("Cannot read changes"),
  );
  render(SessionPanelHarness);
  const panel = await openTab("Git");
  await within(panel).findByRole("alert");
  await within(panel).findByRole("button", { name: /add history view/ });
});

test("the Git refresh button tracks only requests launched by the click", async () => {
  let finishStatus!: (status: WorkspaceGitStatusView) => void;
  vi.spyOn(testDevice.api, "refreshWorkspaceGitStatus").mockImplementation(
    () => new Promise((resolve) => (finishStatus = resolve)),
  );
  render(SessionPanelHarness);
  const panel = await openTab("Git");
  await within(panel).findByRole("button", { name: /add history view/ });
  const refresh = within(panel).getByRole("button", { name: "Refresh" });

  const background = testDevice.queryClient.refetchQueries({
    queryKey: testDevice.workspaceQueries.workspaceKeys.gitChanges("workspace-1"),
  });
  expect(refresh).toBeEnabled();
  await background;

  await fireEvent.click(refresh);
  expect(refresh).toBeDisabled();
  finishStatus({
    workspace_id: "workspace-1",
    repo_root: "/repo",
    branch: "main",
    upstream: null,
    ahead: 0,
    behind: 0,
    staged_count: 0,
    unstaged_count: 0,
    untracked_count: 0,
    conflicted_count: 0,
    clean: true,
    state: "observed",
    failure: null,
    observed_at: "2026-11-20T00:00:00Z",
    updated_at: "2026-11-20T00:00:00Z",
  });
  await waitFor(() => expect(refresh).toBeEnabled());
});

test("opens and focuses a parent commit from the next history page", async () => {
  vi.mocked(testDevice.api.getWorkspaceGitCommit).mockResolvedValue({
    ...commit,
    sha: sha(2),
    parents: [sha(3)],
  });
  render(SessionPanelHarness);
  const panel = await openTab("Git");
  await fireEvent.click(await within(panel).findByRole("button", { name: /fix list/ }));
  await fireEvent.click(await within(panel).findByRole("button", { name: "3333333" }));
  const parent = await within(panel).findByRole("button", { name: /older work/ });
  await waitFor(() => expect(parent).toHaveFocus());
  expect(parent).toHaveAttribute("aria-expanded", "true");
});

test("reads a chosen branch's history and a commit's file diffs without checking out", async () => {
  render(SessionPanelHarness);
  const panel = await openTab("Git");
  // History loads alongside changes, and the checked-out branch shows first.
  await within(panel).findByRole("button", { name: /add history view/ });
  expect(testDevice.api.getWorkspaceGitCommits).toHaveBeenCalledWith(
    "workspace-1",
    "refs/heads/main",
    0,
    expect.anything(),
  );
  const picker = within(panel).getByRole("combobox", { name: "Branch to show: main" });

  // More history loads on request, from the tip the first page read.
  await fireEvent.click(within(panel).getByRole("button", { name: "Load more" }));
  await within(panel).findByRole("button", { name: /older work/ });
  expect(testDevice.api.getWorkspaceGitCommits).toHaveBeenLastCalledWith(
    "workspace-1",
    sha(1),
    2,
    expect.objectContaining({ branch: "refs/heads/main" }),
  );

  // Choosing another branch reads its history; there is no checkout request to make.
  await fireEvent.keyDown(picker, { key: "ArrowDown" });
  await screen.findByRole("option", { name: /origin\/feature/ });
  await fireEvent.keyDown(picker, { key: "End" });
  await fireEvent.keyDown(picker, { key: "Enter" });
  await within(panel).findByRole("button", { name: /feature commit/ });
  expect(testDevice.api.getWorkspaceGitCommits).toHaveBeenLastCalledWith(
    "workspace-1",
    "refs/remotes/origin/feature",
    0,
    expect.anything(),
  );
  expect(
    within(panel).getByRole("combobox", { name: "Branch to show: origin/feature" }),
  ).toBeVisible();

  await fireEvent.click(within(panel).getByRole("button", { name: /feature commit/ }));
  await within(panel).findByText("Explains the change.");
  expect(testDevice.api.getWorkspaceGitCommit).toHaveBeenCalledWith(
    "workspace-1",
    sha(9),
    expect.anything(),
  );
  expect(within(panel).getByRole("button", { name: "docs/new.md" }).title).toBe(
    "docs/old.md → docs/new.md",
  );

  await fireEvent.click(within(panel).getByRole("button", { name: "src/lib.rs" }));
  await waitFor(() =>
    expect(panel.querySelector("[data-git-diff]")?.textContent).toContain("fn new() {}"),
  );
  expect(testDevice.api.getWorkspaceGitCommitDiff).toHaveBeenCalledWith(
    "workspace-1",
    sha(9),
    { path: "src/lib.rs", orig_path: undefined },
    expect.anything(),
  );
  expect(within(panel).getByText("+3")).toBeVisible();

  // Esc steps back to the expanded commit and restores focus to its file row.
  await fireEvent.keyDown(panel, { key: "Escape" });
  await waitFor(() =>
    expect(within(panel).getByRole("button", { name: "src/lib.rs" })).toBe(document.activeElement),
  );
  expect(within(panel).getByRole("button", { name: /feature commit/ })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  expect(
    within(panel).getByRole("combobox", { name: "Branch to show: origin/feature" }),
  ).toBeVisible();
});

test("restores a linked file and replaces its selection as tabs switch and close", async () => {
  history.replaceState({}, "", "?panel=files&file=%2Fwork%2Fnotes.md&keep=1#chat");
  const entries = history.length;
  render(SessionPanelHarness);
  await within(sidePanel()).findByRole("heading", { name: "notes" });
  await fireEvent.click(screen.getByRole("tab", { name: "Git" }));
  expect(Object.fromEntries(new URLSearchParams(location.search))).toEqual({
    keep: "1",
    panel: "git",
  });
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  expect(new URLSearchParams(location.search).get("file")).toBe("/work/notes.md");
  await fireEvent.click(within(sidePanel()).getByRole("button", { name: "Close" }));
  expect(location.search).toBe("?keep=1");
  expect(location.hash).toBe("#chat");
  expect(history.length).toBe(entries);
});

test("following a file link and going back both update the shared URL", async () => {
  vi.mocked(testDevice.fileApi.pathFileContent).mockImplementation(
    async (_, path) => new Response(path.endsWith("notes.md") ? "[Guide](./guide.md)" : "# Guide"),
  );
  history.replaceState({}, "", "?panel=files&file=%2Fwork%2Fnotes.md");
  render(SessionPanelHarness);
  const entries = history.length;
  await fireEvent.click(await within(sidePanel()).findByRole("link", { name: "Preview guide.md" }));
  await within(sidePanel()).findByRole("heading", { name: "Guide" });
  expect(new URLSearchParams(location.search).get("file")).toBe("/work/guide.md");
  await fireEvent.click(within(sidePanel()).getByRole("button", { name: "Back" }));
  expect(new URLSearchParams(location.search).get("file")).toBe("/work/notes.md");
  expect(history.length).toBe(entries);
});

test("locates a recent file in its directory without adding the directory to history", async () => {
  const scroll = vi.fn();
  HTMLElement.prototype.scrollIntoView = scroll;
  try {
    render(SessionPanelHarness);
    await fireEvent.click(screen.getByRole("link", { name: "Preview notes.md" }));
    const panel = sidePanel();
    await within(panel).findByRole("heading", { name: "notes" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Close file" }));
    await fireEvent.contextMenu(within(panel).getByRole("button", { name: "Preview notes.md" }));
    expect(await screen.findByRole("menuitem", { name: "Quote file" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    vi.mocked(testDevice.fileApi.inspectPath).mockResolvedValueOnce({
      kind: "directory",
      truncated: false,
      entries: ["other.md", "notes.md"].map((name) => ({
        name,
        path: `/work/${name}`,
        kind: "file",
      })),
    });
    await fireEvent.click(screen.getByRole("menuitem", { name: "Show in folder" }));
    const selected = await within(panel).findByRole("button", { name: "notes.md" });
    expect(selected).toHaveAttribute("aria-current", "true");
    expect(scroll.mock.contexts).toContain(selected);
    expect(testDevice.fileApi.inspectPath).toHaveBeenLastCalledWith(
      "session-1",
      "/work",
      expect.any(AbortSignal),
    );
    await fireEvent.click(within(panel).getByRole("button", { name: "Close file" }));
    expect(within(panel).getAllByRole("button", { name: /^Preview / })).toHaveLength(1);
  } finally {
    delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  }
});
