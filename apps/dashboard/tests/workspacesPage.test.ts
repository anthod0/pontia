import Toaster from "../src/lib/components/ui/sonner/sonner.svelte";
import { testDevice } from "./deviceFixture";
import { fireEvent, render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import WorkspaceOnboarding from "../src/components/workspaces/WorkspaceOnboarding.svelte";
import WorkspacesPage from "../src/pages/WorkspacesPage.svelte";
const { queryClient } = testDevice;
import type {
  WorkspaceDirectoryListingView,
  WorkspaceRootView,
  WorkspaceView,
} from "../src/api/types";

const mocks = vi.hoisted(() => {
  function writableStore<T>(initial: T) {
    let value = initial;
    const subscribers = new Set<(value: T) => void>();
    return {
      subscribe(run: (value: T) => void) {
        subscribers.add(run);
        run(value);
        return () => subscribers.delete(run);
      },
      set(next: T) {
        value = next;
        for (const run of subscribers) run(value);
      },
      update(updater: (value: T) => T) {
        value = updater(value);
        for (const run of subscribers) run(value);
      },
      get() {
        return value;
      },
    };
  }

  const workspaces = writableStore<WorkspaceView[]>([]);
  const workspacesLoading = writableStore(false);
  const workspacesError = writableStore<string | null>(null);
  const workspaceGitStatuses = writableStore({});
  const workspaceGitStatusErrors = writableStore({});

  return {
    workspaces,
    workspacesLoading,
    workspacesError,
    workspaceGitStatuses,
    workspaceGitStatusErrors,
    roots: [] as WorkspaceRootView[],
    listing: null as WorkspaceDirectoryListingView | null,
    loadWorkspaces: vi.fn(async () => undefined),
    getWorkspace: vi.fn(async () => workspace()),
    listWorkspaceRoots: vi.fn(async () => mocks.roots),
    listWorkspaceRootEntries: vi.fn(async (_rootId: string, path = "") => {
      if (path === "missing-workspace") throw new Error("directory not found");
      if (!mocks.listing || path === mocks.listing.path) return mocks.listing;
      return {
        ...mocks.listing,
        path,
        canonical_path: `${mocks.listing.canonical_path}/${path}`,
        parent_path: "",
        entries: [],
      };
    }),
    loadWorkspaceGitStatus: vi.fn(async () => undefined),
    refreshWorkspaceGitStatus: vi.fn(async () => undefined),
    registerWorkspace: vi.fn(async () => undefined),
    renameWorkspace: vi.fn(async () => undefined),
    deleteWorkspace: vi.fn(async () => undefined),
  };
});

vi.mock("../src/api/client", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = {
    listWorkspaces: async (options: unknown) => {
      await mocks.loadWorkspaces(options);
      const error = mocks.workspacesError.get();
      if (error) throw new Error(error);
      return mocks.workspaces.get();
    },
    listWorkspaceRoots: mocks.listWorkspaceRoots,
    listWorkspaceRootEntries: mocks.listWorkspaceRootEntries,
    getWorkspace: mocks.getWorkspace,
    registerWorkspace: mocks.registerWorkspace,
    renameWorkspace: (workspaceId: string, input: unknown) =>
      mocks.renameWorkspace(workspaceId, input),
    deleteWorkspace: mocks.deleteWorkspace,
  };
  return {
    ...original,
    ...mocked,
    createApi: (device) => ({ ...original.createApi(device), ...mocked }),
  };
});

const workspace = (overrides: Partial<WorkspaceView> = {}): WorkspaceView => ({
  availability: { status: "available", root_id: "root-1", path: "pontia" },
  workspace_id: "workspace-1",
  name: "pontia",
  canonical_path: "/repo/pontia",
  display_path: "/repo/pontia",
  state: "active",
  metadata: {},
  created_at: "2026-05-14T00:00:00Z",
  updated_at: "2026-05-14T00:00:00Z",
  last_used_at: null,
  ...overrides,
});

beforeEach(() => {
  queryClient.clear();
  mocks.roots = [
    { root_id: "root-1", label: "Projects", canonical_path: "/repo", state: "available" },
  ];
  mocks.listing = {
    root_id: "root-1",
    path: "",
    canonical_path: "/repo",
    parent_path: null,
    entries: [
      { name: "pontia", path: "pontia", kind: "directory", is_workspace: true },
      { name: "sandbox", path: "sandbox", kind: "directory", is_workspace: false },
      { name: ".scratch", path: ".scratch", kind: "directory", is_workspace: false },
    ],
    warnings: [],
  };
  mocks.workspaces.set([workspace()]);
  mocks.workspacesLoading.set(false);
  mocks.workspacesError.set(null);
  mocks.workspaceGitStatuses.set({});
  mocks.workspaceGitStatusErrors.set({});
  vi.clearAllMocks();
  mocks.listWorkspaceRootEntries.mockReset();
  mocks.registerWorkspace.mockResolvedValue(workspace());
  mocks.renameWorkspace.mockResolvedValue(workspace());
  mocks.deleteWorkspace.mockResolvedValue(workspace());
});

test("separates unavailable workspaces and checks unknown ones on open", async () => {
  const user = userEvent.setup();
  mocks.workspaces.set([
    workspace({ availability: { status: "unknown", reason: "not_checked" } }),
    workspace({
      workspace_id: "other",
      name: "Other project",
      canonical_path: "/elsewhere/project",
      availability: { status: "unavailable", reason: "outside_root" },
    }),
    workspace({ workspace_id: "inactive", name: "Inactive project", state: "deleted" }),
  ]);
  render(WorkspacesPage);

  const list = await screen.findByRole("list", { name: "Active workspaces" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  expect(within(list).getByText("pontia")).toBeInTheDocument();
  expect(within(list).getByText("/repo/pontia")).toBeInTheDocument();
  expect(within(list).queryByText("Other project")).not.toBeInTheDocument();
  expect(within(list).queryByText("/elsewhere/project")).not.toBeInTheDocument();
  expect(within(list).queryByText("Inactive project")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Open workspace Other project" }),
  ).not.toBeInTheDocument();

  expect(mocks.getWorkspace).not.toHaveBeenCalled();
  expect(mocks.listWorkspaceRootEntries).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Open workspace pontia" }));
  expect(mocks.getWorkspace).toHaveBeenCalledWith("workspace-1");
  expect(mocks.listWorkspaceRootEntries).toHaveBeenLastCalledWith(
    "root-1",
    "pontia",
    expect.objectContaining({ signal: expect.any(AbortSignal) }),
  );
});

test("hides the Unavailable entry when every active workspace is reachable", async () => {
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  await screen.findByRole("list", { name: "Directories" });
  expect(mocks.listWorkspaceRootEntries).toHaveBeenCalledTimes(1);
  expect(mocks.listWorkspaceRootEntries).toHaveBeenCalledWith("root-1", "", expect.anything());
  expect(screen.queryByRole("heading", { name: "Needs attention" })).not.toBeInTheDocument();
});

test("opens the first root on first use and allows collapsing it", async () => {
  const user = userEvent.setup();
  mocks.workspaces.set([]);
  render(WorkspacesPage);

  expect(await screen.findByText("No active workspaces")).toBeInTheDocument();
  await screen.findByRole("list", { name: "Directories" });
  await user.click(screen.getByRole("button", { name: "Collapse Projects" }));
  expect(screen.queryByRole("list", { name: "Directories" })).not.toBeInTheDocument();
});

test("opens a directory with a single click", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  await user.click(await screen.findByRole("button", { name: "Open directory sandbox" }));
  expect(mocks.listWorkspaceRootEntries).toHaveBeenLastCalledWith(
    "root-1",
    "sandbox",
    expect.objectContaining({ signal: expect.any(AbortSignal) }),
  );
});

test("opens the parent directory from the toolbar", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  const parent = await screen.findByRole("button", { name: "Open parent directory" });
  expect(parent).toBeDisabled();

  await user.click(await screen.findByRole("button", { name: "Open directory sandbox" }));
  const path = screen.getByRole("navigation", { name: "Current path" });
  expect(await within(path).findByRole("button", { name: "sandbox" })).toHaveAttribute(
    "aria-current",
    "page",
  );

  await user.click(parent);
  expect(mocks.listWorkspaceRootEntries).toHaveBeenLastCalledWith(
    "root-1",
    "",
    expect.objectContaining({ signal: expect.any(AbortSignal) }),
  );
  await vi.waitFor(() => expect(parent).toBeDisabled());
  expect(within(path).queryByRole("button", { name: "sandbox" })).not.toBeInTheDocument();
});

test("hides dot-directories by default and allows showing them", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  await screen.findByRole("list", { name: "Directories" });
  const showHiddenButton = screen.getByRole("button", { name: "Show hidden" });
  expect(showHiddenButton).toHaveAttribute("aria-pressed", "false");
  expect(screen.queryByRole("button", { name: "Open directory .scratch" })).not.toBeInTheDocument();

  await user.click(showHiddenButton);

  expect(showHiddenButton).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Open directory .scratch" })).toBeInTheDocument();
});

test("revokes outside-root workspaces from the attention group", async () => {
  const user = userEvent.setup();
  mocks.roots = [
    { root_id: "root-1", label: "Projects", canonical_path: "/repo/project", state: "available" },
  ];
  mocks.workspaces.set([
    workspace({
      workspace_id: "inside",
      name: "inside",
      canonical_path: "/repo/project/app",
      display_path: "/repo/project/app",
    }),
    workspace({
      workspace_id: "outside",
      name: "outside",
      canonical_path: "/repo/project-other/app",
      display_path: "/repo/project-other/app",
      availability: { status: "unavailable", reason: "outside_root" },
    }),
  ]);

  render(WorkspacesPage);

  const list = await screen.findByRole("list", { name: "Unavailable workspaces" });
  expect(within(list).getByText("/repo/project-other/app")).toBeInTheDocument();
  expect(within(list).queryByText("/repo/project/app")).not.toBeInTheDocument();

  await fireEvent.keyDown(await screen.findByRole("button", { name: "More actions · outside" }), {
    key: "Enter",
  });
  await user.click(await screen.findByRole("menuitem", { name: "Revoke outside" }));
  expect(mocks.deleteWorkspace).not.toHaveBeenCalled();
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", {
      name: "Remove registration",
    }),
  );

  expect(mocks.deleteWorkspace).toHaveBeenCalledWith("outside");
});

test("lists workspaces with missing directories under Unavailable", async () => {
  const user = userEvent.setup();
  mocks.roots = [
    { root_id: "root-1", label: "Projects", canonical_path: "/repo/project", state: "available" },
  ];
  const missing = workspace({
    workspace_id: "missing",
    name: "missing-workspace",
    canonical_path: "/repo/project/missing-workspace",
    display_path: "/repo/project/missing-workspace",
    availability: { status: "unavailable", reason: "missing_directory" },
  });
  mocks.getWorkspace.mockResolvedValueOnce(missing);
  mocks.workspaces.set([
    { ...missing, availability: { status: "unknown", reason: "not_checked" } },
  ]);
  render(Toaster);
  render(WorkspacesPage);

  await user.click(await screen.findByRole("button", { name: "Open workspace missing-workspace" }));
  const alert = await screen.findByRole("alert");
  await fireEvent.click(within(alert).getByRole("button", { name: "Close notification" }));
  expect(mocks.listWorkspaceRootEntries).not.toHaveBeenCalled();

  const list = await screen.findByRole("list", { name: "Unavailable workspaces" });
  expect(within(list).getByText("/repo/project/missing-workspace")).toBeInTheDocument();
  expect(within(list).getByText("Missing directory")).toBeInTheDocument();

  await fireEvent.keyDown(
    await screen.findByRole("button", { name: "More actions · missing-workspace" }),
    { key: "Enter" },
  );
  await user.click(await screen.findByRole("menuitem", { name: "Revoke missing-workspace" }));
  expect(mocks.deleteWorkspace).not.toHaveBeenCalled();
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", {
      name: "Remove registration",
    }),
  );

  expect(mocks.deleteWorkspace).toHaveBeenCalledWith("missing");
});

test("activates a directory and clears a workspace name inline", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  const activateButton = await screen.findByRole("button", { name: "Activate sandbox" });
  await vi.waitFor(() => expect(activateButton).toBeEnabled());
  await user.click(activateButton);

  expect(mocks.registerWorkspace).toHaveBeenCalledWith({
    root_id: "root-1",
    path: "sandbox",
    name: "sandbox",
  });

  await fireEvent.keyDown(await screen.findByRole("button", { name: "More actions · pontia" }), {
    key: "Enter",
  });
  await user.click(await screen.findByRole("menuitem", { name: "Rename pontia" }));

  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  const input = screen.getByLabelText("Display name");
  expect(input).toHaveValue("pontia");
  await user.clear(input);
  await user.keyboard("{Enter}");
  expect(mocks.renameWorkspace).toHaveBeenCalledWith("workspace-1", { name: null });
});

test("shows a directory load error inside the browser and keeps navigation usable", async () => {
  const user = userEvent.setup();
  mocks.listWorkspaceRootEntries.mockImplementation(async (_rootId: string, path = "") => {
    if (path === "sandbox") throw new Error("Directory not found");
    return mocks.listing;
  });
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  await user.click(await screen.findByRole("button", { name: "Open directory sandbox" }));

  const alert = await screen.findByRole("alert");
  expect(within(alert).getByText("Cannot open this directory")).toBeInTheDocument();
  expect(within(alert).getByText("Directory not found")).toBeInTheDocument();
  expect(screen.queryByText("No root opened")).not.toBeInTheDocument();

  await user.click(within(alert).getByRole("button", { name: "Retry" }));
  expect(mocks.listWorkspaceRootEntries).toHaveBeenLastCalledWith(
    "root-1",
    "sandbox",
    expect.objectContaining({ signal: expect.any(AbortSignal) }),
  );

  await user.click(screen.getByRole("button", { name: "Open parent directory" }));
  expect(await screen.findByRole("list", { name: "Directories" })).toBeInTheDocument();
  await vi.waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("replaces the browser with a retryable error when roots fail to load", async () => {
  const user = userEvent.setup();
  mocks.listWorkspaceRoots.mockRejectedValueOnce(new Error("Pontia is offline"));
  render(WorkspacesPage);

  const alert = await screen.findByRole("alert");
  expect(within(alert).getByText("Workspace browser unavailable")).toBeInTheDocument();
  expect(within(alert).getByText("Pontia is offline")).toBeInTheDocument();

  await user.click(within(alert).getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("list", { name: "Active workspaces" })).toBeInTheDocument();
});

test("keeps the directory open after an activation failure", async () => {
  render(Toaster);
  const user = userEvent.setup();
  mocks.registerWorkspace.mockRejectedValueOnce(new Error("Permission denied"));
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));

  const activateButton = await screen.findByRole("button", { name: "Activate sandbox" });
  await vi.waitFor(() => expect(activateButton).toBeEnabled());
  await user.click(activateButton);

  const alert = await screen.findByRole("alert");
  expect(within(alert).getByText("Permission denied")).toBeInTheDocument();
  expect(screen.getByRole("list", { name: "Directories" })).toBeInTheDocument();

  await fireEvent.click(within(alert).getByRole("button", { name: "Close notification" }));
  await vi.waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});

test("keeps the inline editor open after a failed save", async () => {
  render(Toaster);
  const user = userEvent.setup();
  mocks.renameWorkspace.mockRejectedValueOnce(new Error("Name already taken"));
  render(WorkspacesPage);

  await fireEvent.keyDown(await screen.findByRole("button", { name: "More actions · pontia" }), {
    key: "Enter",
  });
  await user.click(await screen.findByRole("menuitem", { name: "Rename pontia" }));

  await user.click(screen.getByRole("button", { name: "Save" }));

  expect(await screen.findByRole("alert")).toHaveTextContent("Name already taken");
  expect(screen.getByLabelText("Display name")).toBeVisible();
});

test("aborts initial settings workspace requests when the page unmounts", async () => {
  mocks.loadWorkspaces.mockImplementationOnce(() => new Promise(() => {}));
  mocks.listWorkspaceRoots.mockImplementationOnce(() => new Promise(() => {}));
  const { unmount } = render(WorkspacesPage);

  await vi.waitFor(() => expect(mocks.loadWorkspaces).toHaveBeenCalled());
  const workspaceOptions = mocks.loadWorkspaces.mock.calls[0][0] as
    | { signal?: AbortSignal }
    | undefined;
  await vi.waitFor(() => expect(mocks.listWorkspaceRoots).toHaveBeenCalled());
  const rootsOptions = mocks.listWorkspaceRoots.mock.calls[0][0] as
    | { signal?: AbortSignal }
    | undefined;

  expect(workspaceOptions?.signal).toBeInstanceOf(AbortSignal);
  expect(rootsOptions?.signal).toBeInstanceOf(AbortSignal);
  expect(workspaceOptions?.signal?.aborted).toBe(false);
  expect(rootsOptions?.signal?.aborted).toBe(false);

  unmount();

  await vi.waitFor(() => expect(workspaceOptions?.signal?.aborted).toBe(true));
  await vi.waitFor(() => expect(rootsOptions?.signal?.aborted).toBe(true));
});

test("onboarding loads only the opened directory when many workspaces are registered", async () => {
  mocks.workspaces.set(
    Array.from({ length: 30 }, (_, index) =>
      workspace({
        workspace_id: `workspace-${index}`,
        canonical_path: `/repo/project-${index}`,
        availability: { status: "available", root_id: "root-1", path: `project-${index}` },
      }),
    ),
  );
  render(WorkspaceOnboarding, { canContinue: true, onContinue: vi.fn() });

  await screen.findByRole("list", { name: "Active workspaces" });
  expect(mocks.listWorkspaceRootEntries).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Browse Projects" }));
  await screen.findByRole("list", { name: "Directories" });
  await vi.waitFor(() => expect(mocks.loadWorkspaces).toHaveBeenCalled());
  expect(mocks.listWorkspaceRootEntries).toHaveBeenCalledTimes(1);
  expect(mocks.listWorkspaceRootEntries).toHaveBeenCalledWith("root-1", "", expect.anything());
});

test("refresh updates availability without changing workspace paths or registration", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  expect(await screen.findByRole("button", { name: "Open workspace pontia" })).toBeEnabled();

  mocks.workspaces.set([
    workspace({ availability: { status: "unknown", reason: "check_failed" } }),
  ]);
  await user.click(screen.getByRole("button", { name: "Refresh" }));
  await vi.waitFor(() =>
    expect(screen.queryByRole("button", { name: "Open workspace pontia" })).not.toBeInTheDocument(),
  );
  expect(
    within(screen.getByRole("list", { name: "Unavailable workspaces" })).getAllByRole("listitem"),
  ).toHaveLength(1);

  mocks.workspaces.set([workspace()]);
  await user.click(screen.getByRole("button", { name: "Refresh" }));
  expect(await screen.findByRole("button", { name: "Open workspace pontia" })).toBeEnabled();
  expect(screen.queryByRole("heading", { name: "Needs attention" })).not.toBeInTheDocument();
  expect(mocks.deleteWorkspace).not.toHaveBeenCalled();
  expect(mocks.listWorkspaceRootEntries).not.toHaveBeenCalled();
});

test("a failed directory request does not change workspace availability", async () => {
  mocks.listWorkspaceRootEntries.mockRejectedValueOnce(new Error("Network error"));
  render(WorkspacesPage);
  await fireEvent.click(await screen.findByRole("button", { name: "Browse Projects" }));
  await screen.findByRole("alert");

  expect(await screen.findByRole("button", { name: "Open workspace pontia" })).toBeEnabled();
  expect(screen.queryByRole("heading", { name: "Needs attention" })).not.toBeInTheDocument();
});

test("filters by name and path locally and shows last use for unnamed workspaces", async () => {
  const user = userEvent.setup();
  mocks.roots[0].root_id = "home";
  const lastUsed = "2026-05-14T00:00:00Z";
  mocks.workspaces.set([
    workspace({
      name: null,
      last_used_at: lastUsed,
      availability: { status: "unknown", reason: "not_checked" },
    }),
  ]);
  render(WorkspacesPage);
  const search = await screen.findByRole("searchbox");
  expect(screen.getByText("pontia")).toBeVisible();
  expect(screen.getByText("~/pontia")).toBeVisible();
  expect(screen.getByTitle(/^Last used/)).toHaveAttribute("datetime", lastUsed);
  expect(screen.getByText("1 workspace")).toBeVisible();
  await user.type(search, "missing");
  expect(screen.getByText("No matching workspaces")).toBeVisible();
  await user.clear(search);
  await user.type(search, "/REPO/");
  expect(screen.getByText("pontia")).toBeVisible();
  expect(mocks.loadWorkspaces).toHaveBeenCalledTimes(1);
});

test("add opens the first root, switching roots closes the previous one", async () => {
  const user = userEvent.setup();
  mocks.roots.push({
    root_id: "other",
    label: "Data",
    canonical_path: "/data",
    state: "available",
  });
  render(WorkspacesPage);
  await user.click(await screen.findByRole("button", { name: "Add workspace" }));
  const root = screen.getByRole("button", { name: "Collapse Projects" });
  expect(root).toHaveAttribute("aria-expanded", "true");
  await user.click(screen.getByRole("button", { name: "Browse Data" }));
  expect(root).toHaveAttribute("aria-expanded", "false");
  expect(screen.getByRole("button", { name: "Collapse Data" })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
});

test("activates the current directory from the breadcrumb toolbar", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  await user.click(await screen.findByRole("button", { name: "Browse Projects" }));
  await user.click(await screen.findByRole("button", { name: "Open directory sandbox" }));
  await user.click(await screen.findByRole("button", { name: "Activate current directory" }));
  expect(mocks.registerWorkspace).toHaveBeenCalledWith({
    root_id: "root-1",
    path: "sandbox",
    name: "sandbox",
  });
});

test("deactivates a registration from the enabled group", async () => {
  const user = userEvent.setup();
  render(WorkspacesPage);
  expect(await screen.findByText(/never deletes files/)).toBeVisible();
  await fireEvent.keyDown(await screen.findByRole("button", { name: "More actions · pontia" }), {
    key: "Enter",
  });
  await user.click(await screen.findByRole("menuitem", { name: "Deactivate pontia" }));
  expect(mocks.deleteWorkspace).not.toHaveBeenCalled();
  await user.click(
    within(await screen.findByRole("alertdialog")).getByRole("button", {
      name: "Remove registration",
    }),
  );
  expect(mocks.deleteWorkspace).toHaveBeenCalledWith("workspace-1");
});
