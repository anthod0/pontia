// Run on the English homepage with playwright-cli run-code --filename tests/browser/dashboard-demo-flow.js
// oxlint-disable-next-line no-unused-vars -- playwright-cli supplies the page.
async function verifyConversationFlow(page, capture = async () => {}) {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  const frame = page.locator(".dashboard-preview .window");
  const nav = frame.getByRole("navigation");
  const field = frame.getByRole("status", { name: "Next message" });
  const send = frame.getByRole("button", { name: "Send", exact: true });
  const feed = frame.getByRole("log");
  const rows = feed.locator("[data-message]");
  async function checkFocus() {
    if (!(await frame.evaluate((node) => node === document.activeElement)))
      throw new Error("The demo window lost focus");
  }
  async function select(name) {
    await nav.getByRole("button", { name }).click();
    await checkFocus();
  }

  async function checkWidth() {
    for (const target of [
      page.locator("html"),
      frame,
      frame.locator(".dashboard-demo"),
      feed,
      field,
    ]) {
      if (!(await target.evaluate((node) => node.scrollWidth === node.clientWidth)))
        throw new Error(
          "Horizontal overflow in " + (await target.evaluate((node) => node.tagName)),
        );
    }
  }

  for (const [name, kind] of [
    ["Atlas", "bot"],
    ["Directory layout", "topic"],
    ["Build the directory", "session"],
  ]) {
    await select(name);
    const initial = await rows.count();
    await checkWidth();
    await capture(kind + "-prefill", frame);
    for (let step = 0; step < 2; step++) {
      const prompt = await field.innerText();
      if (!prompt || !(await send.isEnabled())) throw new Error("Missing prefill in " + name);
      if (step === 0) {
        await field.click();
        await checkFocus();
      }
      if (step === 0 || kind === "topic") await page.keyboard.press("Enter");
      else await send.click();
      await checkFocus();
      const sentIndex = initial + step * 2;
      await rows.nth(sentIndex).getByText(prompt, { exact: true }).waitFor();
      if (step === 0 && kind === "bot") {
        await select("Clover");
        if ((await rows.count()) !== 4) throw new Error("Pending message crossed threads");
        await select(name);
      }
      await rows.nth(sentIndex + 1).waitFor();
      if (
        !(await feed.evaluate((node) => node.scrollHeight - node.clientHeight - node.scrollTop < 2))
      )
        throw new Error("New reply is below the visible log");
      await checkFocus();
      if (step === 0) {
        if ((await field.innerText()) === prompt) throw new Error("Prefill did not advance");
        await capture(kind + "-reply", frame);
      }
    }
    if (!(await send.isDisabled()) || (await field.innerText()) !== "Conversation complete")
      throw new Error("Completed script still accepts input");
    await checkWidth();
    await capture(kind + "-complete", frame);
  }
  await select("Atlas");
  if (!(await send.isDisabled())) throw new Error("Completed progress was lost");
  for (const width of [1024, 760]) {
    await page.setViewportSize({ width, height: 844 });
    await select("Clover");
    await checkWidth();
  }
}
