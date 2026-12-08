import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import DeviceOnboarding from "../../src/modes/public/DeviceOnboarding.svelte";

test("an active CLI session starts with remote enable and can reveal full setup", async () => {
  render(DeviceOnboarding, {
    hasActiveCliSession: true,
    checking: false,
    onCheck: vi.fn(async () => false),
  });

  expect(screen.getByText("pontia remote enable")).toBeInTheDocument();
  expect(screen.queryByText("npx @pontia/cli init")).not.toBeInTheDocument();

  await userEvent.click(
    screen.getByRole("button", {
      name: /Connecting a different computer.*See full setup steps/,
    }),
  );

  expect(screen.getByText("npx @pontia/cli init")).toBeInTheDocument();
  expect(screen.queryByText("pontia remote enable")).not.toBeInTheDocument();
});

test("an account without an active CLI session keeps the full setup flow", () => {
  render(DeviceOnboarding, {
    hasActiveCliSession: false,
    checking: false,
    onCheck: vi.fn(async () => false),
  });

  expect(screen.getByRole("link", { name: "Download Pontia.pkg for macOS" })).toHaveAttribute(
    "href",
    "https://pontia.dev/download/macos",
  );
  expect(screen.getByText("npx @pontia/cli init")).toBeInTheDocument();
  expect(screen.queryByText("pontia remote enable")).not.toBeInTheDocument();
});
