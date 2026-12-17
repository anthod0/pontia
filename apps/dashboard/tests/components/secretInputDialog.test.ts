import { render, screen, fireEvent } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import SecretInputDialog from "../../src/components/chat/SecretInputDialog.svelte";

const saved = {
  name: "Dev",
  path: "/device/secrets/Dev",
  masked_preview: "*******",
  updated_at: "",
  created_at: "",
};
beforeEach(() => {
  vi.spyOn(testDevice.api, "listSecrets").mockImplementation(async (options) => ({
    secrets: options?.name?.toLowerCase() === "dev" ? [saved] : [],
    next_cursor: null,
  }));
  vi.spyOn(testDevice.api, "saveSecret").mockResolvedValue(saved);
});
afterEach(() => vi.restoreAllMocks());

test("keeps pasted CRLF bytes through subsequent edits and pasted ranges", async () => {
  const onConfirm = vi.fn();
  render(SecretInputDialog, { open: true, onConfirm, onClose: vi.fn() });
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "new-key" } });
  const paste = (target: HTMLElement, text: string) =>
    fireEvent.paste(target, { clipboardData: { getData: () => text } });
  await paste(screen.getByLabelText("Value", { exact: true }), "a\r\nb");
  const field = screen.getByLabelText("Value", { exact: true }) as HTMLTextAreaElement;
  field.setSelectionRange(field.value.length, field.value.length);
  await paste(field, "x\ny");
  field.value += "!";
  await fireEvent.input(field);
  await fireEvent.click(screen.getByRole("button", { name: "Save", exact: true }));
  expect(testDevice.api.saveSecret).toHaveBeenCalledWith("new-key", "a\r\nbx\ny!", false);
  expect(onConfirm).toHaveBeenCalledWith(saved);
});

test("shows name format guidance only while the entered name is invalid", async () => {
  render(SecretInputDialog, { open: true, onConfirm: vi.fn(), onClose: vi.fn() });
  const label = screen.getByLabelText("Name");
  const guidance = /Use letters/;
  expect(screen.queryByText(guidance)).not.toBeInTheDocument();

  for (const value of ["bad/key", ".key", "bad..key", "a".repeat(256)]) {
    await fireEvent.input(label, { target: { value } });
    expect(label).toHaveAttribute("aria-invalid", "true");
    expect(label).toHaveAccessibleDescription(guidance);
    expect(screen.getByText(guidance)).toBeVisible();
  }

  for (const value of ["dev.API_key-1", ""]) {
    await fireEvent.input(label, { target: { value } });
    expect(label).toHaveAttribute("aria-invalid", "false");
    expect(screen.queryByText(guidance)).not.toBeInTheDocument();
  }
});

test("requires a name and confirms a case-insensitive overwrite", async () => {
  const onConfirm = vi.fn();
  const view = render(SecretInputDialog, { open: true, onConfirm, onClose: vi.fn() });
  const secret = screen.getByLabelText("Value", { exact: true });
  const label = screen.getByLabelText("Name");
  await fireEvent.input(secret, { target: { value: "sample-credential" } });
  expect(label).toHaveValue("");
  expect(screen.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
  await fireEvent.input(label, { target: { value: " dEv " } });
  expect(secret).toHaveValue("sample-credential");
  await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(onConfirm).not.toHaveBeenCalled();
  await view.rerender({ open: true, onConfirm, onClose: vi.fn() });
  expect(screen.getByLabelText("Value", { exact: true })).toHaveValue("");
  expect(screen.getByLabelText("Name")).toHaveValue("");
  await fireEvent.input(screen.getByLabelText("Value", { exact: true }), {
    target: { value: "new-sample" },
  });
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: " dEv " } });
  await fireEvent.click(screen.getByRole("button", { name: "Rotate", exact: true }));
  expect(testDevice.api.saveSecret).toHaveBeenCalledWith("dEv", "new-sample", true);
  expect(onConfirm).toHaveBeenCalledWith(saved);
});

test("rotates using a masked current value and a blank new value", async () => {
  render(SecretInputDialog, { open: true, editing: saved, onConfirm: vi.fn(), onClose: vi.fn() });
  expect(screen.getByRole("heading", { name: "Rotate Dev" })).toBeVisible();
  expect(screen.getByText(saved.masked_preview)).toBeVisible();
  expect(testDevice.api.listSecrets).not.toHaveBeenCalled();
  const field = screen.getByLabelText("New value");
  expect(field).toHaveValue("");
  await fireEvent.input(field, { target: { value: "new-value" } });
  await fireEvent.click(screen.getByRole("button", { name: "Rotate", exact: true }));
  expect(testDevice.api.saveSecret).toHaveBeenCalledWith("Dev", "new-value", true);
});

test("keeps long multiline secrets in a shrinkable grid item without changing the value", async () => {
  render(SecretInputDialog, { open: true, editing: saved, onConfirm: vi.fn(), onClose: vi.fn() });
  await fireEvent.click(screen.getByRole("button", { name: "Multiline" }));
  const field = screen.getByLabelText("New value");
  expect(field.parentElement).toHaveClass("min-w-0");
  const token = "A".repeat(4096);
  await fireEvent.input(field, { target: { value: token } });
  await fireEvent.click(screen.getByRole("button", { name: "Show" }));
  expect(field).toHaveValue(token);
  await fireEvent.click(screen.getByRole("button", { name: "Rotate", exact: true }));
  expect(testDevice.api.saveSecret).toHaveBeenCalledWith("Dev", token, true);
});

test("wraps the full secret name in rotation and duplicate warnings", async () => {
  const name = "PRODUCTION_".repeat(22);
  const editing = { ...saved, name };
  const props = { open: true, onConfirm: vi.fn(), onClose: vi.fn() };
  const view = render(SecretInputDialog, { ...props, editing });
  expect(screen.getByRole("heading", { name: `Rotate ${name}` })).toHaveClass("wrap-anywhere");
  view.unmount();
  vi.mocked(testDevice.api.listSecrets).mockResolvedValue({
    secrets: [editing],
    next_cursor: null,
  });
  render(SecretInputDialog, props);
  await fireEvent.input(screen.getByLabelText("Name"), { target: { value: name } });
  expect(await screen.findByText(new RegExp(name))).toHaveClass("wrap-anywhere");
});

test.each([
  ["", "secret.txt"],
  ["   ", "secret.txt"],
  [" Dev ", "Dev.secret.txt"],
  [" Dev.secret.txt ", "Dev.secret.txt"],
])("attaches %j as a regular file without accessing the vault", async (name, filename) => {
  const onUpload = vi.fn();
  const onConfirm = vi.fn();
  render(SecretInputDialog, { open: true, onUpload, onConfirm, onClose: vi.fn() });
  expect(screen.getByRole("checkbox")).not.toBeChecked();
  const label = screen.getByLabelText("Name (optional)");
  expect(label).not.toBeRequired();
  await fireEvent.input(label, { target: { value: name } });
  await fireEvent.input(screen.getByLabelText("Value", { exact: true }), {
    target: { value: " sample-credential " },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Add" }));
  const file = onUpload.mock.calls[0][0];
  expect(file).toBeInstanceOf(File);
  expect(file.name).toBe(filename);
  expect(await file.text()).toBe(" sample-credential ");
  expect(testDevice.api.listSecrets).not.toHaveBeenCalled();
  expect(testDevice.api.saveSecret).not.toHaveBeenCalled();
  expect(onConfirm).not.toHaveBeenCalled();
});

test("opting into vault storage requires a name and saves a device secret", async () => {
  const onUpload = vi.fn();
  const onConfirm = vi.fn();
  render(SecretInputDialog, { open: true, onUpload, onConfirm, onClose: vi.fn() });
  await fireEvent.click(screen.getByRole("checkbox", { name: "Save to secret vault" }));
  await fireEvent.input(screen.getByLabelText("Value", { exact: true }), {
    target: { value: "sample-credential" },
  });
  const label = screen.getByLabelText("Name");
  expect(label).toBeRequired();
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  await fireEvent.input(label, { target: { value: "Dev" } });
  await fireEvent.click(await screen.findByRole("button", { name: "Rotate" }));
  expect(testDevice.api.saveSecret).toHaveBeenCalledWith("Dev", "sample-credential", true);
  expect(onConfirm).toHaveBeenCalledWith(saved);
  expect(onUpload).not.toHaveBeenCalled();
});
