// Run on the English homepage with playwright-cli run-code --filename tests/browser/dashboard-demo-stream-menu.js
// oxlint-disable-next-line no-unused-vars -- playwright-cli supplies the page.
async function verifyStreamMenus(page, capture = async () => {}) {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  const frame = page.locator(".dashboard-preview .window");
  const nav = frame.getByRole("navigation");
  const feed = frame.getByRole("log");
  const rows = feed.locator("[data-message]");
  const menu = frame.getByRole("menu", { name: "More actions" });
  const panel = frame.getByRole("complementary", { name: "Conversation sidebar" });
  const context = panel.getByRole("tabpanel", { name: "Context", exact: true });

  for (const thread of ["Atlas", "Directory layout", "Keyboard navigation", "Clover"]) {
    await nav.getByRole("button", { name: thread }).click();
    const send = frame.getByRole("button", { name: "Send", exact: true });
    while (await send.isEnabled()) {
      const before = await rows.count();
      await send.click();
      await rows.nth(before + 1).waitFor();
    }
    for (let i = 0; i < (await rows.count()); i++) {
      const row = rows.nth(i);
      const more = row.getByRole("button", { name: "More actions" });
      await more.click();
      const items = menu.getByRole("menuitem");
      await items.last().waitFor();
      const labels = await items.allTextContents();
      if (
        !/^Copy,Context,(Mark done|Mark as todo),(Bookmark|Remove bookmark)$/.test(labels.join(","))
      )
        throw new Error("Missing message actions on " + thread + " row " + i);
      for (const item of await items.all()) {
        await item.click({ trial: true });
      }
      if (thread === "Atlas" && i === 0) {
        await menu.getByRole("menuitem", { name: "Context" }).hover();
        await capture("chat-stream-menu", frame);
      }
      await menu.getByRole("menuitem", { name: "Context" }).click();
      const selected = context.locator('[data-row="' + i + '"][aria-current="true"]');
      await selected.getByText("This message").waitFor();
      if (thread === "Atlas" && i === 0) await capture("chat-stream-context", frame);
    }
  }

  // The same newly sent message can appear in both saved lists independently.
  const last = rows.last().getByRole("button", { name: "More actions" });
  for (const label of ["Mark as todo", "Bookmark"]) {
    await last.click();
    await menu.getByRole("menuitem", { name: label, exact: true }).click();
  }
  await panel.getByRole("tab", { name: "Messages", exact: true }).click();
  const text = await rows.last().locator(".rounded-panel").innerText();
  for (const [list, clear] of [
    ["Todo", "Mark done"],
    ["Bookmarks", "Remove bookmark"],
  ]) {
    await panel.getByRole("tab", { name: new RegExp(list) }).click();
    const saved = panel
      .getByRole("tabpanel", { name: new RegExp(list) })
      .locator(".marked-row")
      .filter({ hasText: text });
    await saved.getByRole("button", { name: clear, exact: true }).click();
    await saved.waitFor({ state: "detached" });
  }
}
