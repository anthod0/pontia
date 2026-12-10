// Run on the English homepage with playwright-cli run-code --filename tests/browser/dashboard-demo-flow.js
// oxlint-disable-next-line no-unused-vars -- playwright-cli supplies the page.
async function verifyConversationFlow(page, capture = async () => {}) {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  const frame = page.locator(".dashboard-preview .window");
  const nav = frame.getByRole("navigation");
  const field = frame.getByRole("textbox", { name: "Next message" });
  const send = frame.getByRole("button", { name: "Send", exact: true });
  const feed = frame.getByRole("log");
  const rows = feed.locator("[data-message]");
  const select = (name) => nav.getByRole("button", { name }).click();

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
      const prompt = await field.inputValue();
      if (!prompt || !(await field.isEnabled())) throw new Error("Missing prefill in " + name);
      if (step === 0) await field.press("Enter");
      else if (kind === "topic") await page.keyboard.press("Enter");
      else await send.click();
      if (!(await frame.evaluate((node) => node.contains(document.activeElement))))
        throw new Error("Sending a message moved focus outside the demo");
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
      if (!(await frame.evaluate((node) => node.contains(document.activeElement))))
        throw new Error("Receiving a reply moved focus outside the demo");
      if (step === 0) {
        if ((await field.inputValue()) === prompt) throw new Error("Prefill did not advance");
        await capture(kind + "-reply", frame);
      }
    }
    if (!(await field.isDisabled()) || !(await send.isDisabled()) || (await field.inputValue()))
      throw new Error("Completed script still accepts input");
    await checkWidth();
    await capture(kind + "-complete", frame);
  }
  await select("Atlas");
  if (!(await field.isDisabled())) throw new Error("Completed progress was lost");
  for (const width of [1024, 760]) {
    await page.setViewportSize({ width, height: 844 });
    await select("Clover");
    await checkWidth();
  }
}
