import { render } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { get } from "svelte/store";
import { afterEach, expect, test } from "vitest";
import AppearanceSettings from "../../src/components/settings/AppearanceSettings.svelte";
import { applyFontSize, fontSizePreference } from "../../src/lib/fontSize";

afterEach(() => {
  fontSizePreference.set("medium");
  delete document.documentElement.dataset.fontSize;
});

test("stores and applies a font size", () => {
  fontSizePreference.set("large");
  expect(localStorage.getItem("pontia.fontSize")).toBe("large");

  applyFontSize("large");
  expect(document.documentElement.dataset.fontSize).toBe("large");
});

test("selects a font size from Settings", async () => {
  const user = userEvent.setup();
  const { getByRole } = render(AppearanceSettings);

  await user.click(getByRole("radio", { name: "Large" }));
  expect(get(fontSizePreference)).toBe("large");
  expect(localStorage.getItem("pontia.fontSize")).toBe("large");
});
