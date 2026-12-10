// Run on the English homepage with playwright-cli run-code --filename tests/browser/dashboard-demo.js
// oxlint-disable-next-line no-unused-vars -- playwright-cli supplies the page.
async function verifyDashboardDemo(page, capture = async () => {}) {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  const frame = page.locator(".dashboard-preview .window");
  const demo = frame.locator(".dashboard-demo");
  const nav = demo.getByRole("navigation");
  const panel = demo.getByRole("complementary", { name: "Conversation sidebar" });
  const feed = demo.getByRole("log");
  const tab = (name) => panel.getByRole("tab", { name, exact: true });
  const content = (name) => panel.getByRole("tabpanel", { name, exact: true });
  const messageLink = feed.getByRole("link", { name: /localhost/ });

  async function selectThread(name) {
    const row = nav.getByRole("button", { name, exact: false });
    const previous = await feed.innerText();
    await row.click();
    if (
      (await row.getAttribute("aria-current")) !== "page" ||
      previous === (await feed.innerText())
    )
      throw new Error("Conversation selection did not change the message stream");
  }

  await content("Messages").waitFor();
  await frame.scrollIntoViewIfNeeded();
  async function wheelOverFeed() {
    await feed.hover();
    const before = await page.evaluate(() => scrollY);
    await page.mouse.wheel(0, 160);
    return before;
  }

  const inactiveY = await wheelOverFeed();
  await page.waitForFunction((y) => scrollY > y, inactiveY);
  if (await feed.evaluate((node) => node.scrollTop !== 0))
    throw new Error("Inactive demo scrolled its messages");
  await capture("inactive", frame);

  await frame.locator(".window-bar").click();
  const activeY = await wheelOverFeed();
  await page.waitForFunction(
    () => document.querySelector(".dashboard-demo [role=log]").scrollTop > 0,
  );
  await feed.evaluate((node) => (node.scrollTop = node.scrollHeight));
  await wheelOverFeed();
  await page.waitForTimeout(150);
  if ((await page.evaluate(() => scrollY)) !== activeY)
    throw new Error("Active demo scrolled the page at the message boundary");
  await capture("active", frame);
  await page.keyboard.press("Escape");
  const escapedY = await wheelOverFeed();
  await page.waitForFunction((y) => scrollY > y, escapedY);
  await feed.evaluate((node) => (node.scrollTop = 0));
  await capture("01-bot-messages", frame);
  await panel.getByRole("tab", { name: /Bookmarks/ }).click();
  await content("Messages")
    .getByText(/# Keyboard navigation/)
    .waitFor();
  await selectThread("Directory layout");
  await feed.getByRole("button", { name: "Open todo" }).click();
  await content("Messages")
    .getByText(/Should we keep the owner/)
    .waitFor();
  await messageLink.click();
  await content("Preview")
    .getByText(await messageLink.getAttribute("href"), { exact: true })
    .waitFor();
  await capture("02-topic-preview", frame);
  await selectThread("Keyboard navigation");
  await panel.getByRole("tab", { name: /Bookmarks/ }).click();
  await content("Messages")
    .getByText(/Escape takes you back/)
    .waitFor();

  await selectThread("Check focus restoration");
  await content("Files").waitFor();
  await tab("Git").click();
  const git = content("Git");
  await git.getByRole("button", { name: /ProjectList.svelte/ }).click();
  await git.getByRole("button", { name: "Next file" }).click();
  await git.getByRole("heading", { name: /directory-review.md/ }).waitFor();
  await git.getByRole("button", { name: "Back to changes" }).click();
  await git.getByRole("button", { name: "History" }).waitFor();
  await feed.getByRole("button", { name: /Preview keyboard check/ }).click();
  const files = content("Files");
  await files.getByRole("tab", { name: "Source" }).click();
  await files.locator("pre").filter({ hasText: "# Keyboard check" }).waitFor();
  await files.getByRole("tab", { name: "Preview" }).click();
  await files.getByRole("heading", { name: "Keyboard check" }).waitFor();
  await capture("03-session-file", frame);
  await selectThread("Build the directory");
  await tab("Preview").click();
  await tab("Files").click();
  await content("Files").getByRole("heading", { name: "Recently opened" }).waitFor();

  await selectThread("Atlas");
  await feed.getByRole("button", { name: "View message context" }).last().click();
  await content("Context")
    .getByText(/Should archived projects/)
    .waitFor();
  await content("Context").getByRole("button", { name: "Show", exact: true }).first().click();
  if (!(await feed.locator(":focus").innerText()).includes("ready for Friday"))
    throw new Error("Context jump did not focus the selected message");
  await tab("Search").click();
  const search = content("Search");
  await search.getByRole("searchbox").fill("archived");
  await search.getByRole("button", { name: /Should archived projects/ }).click();
  if (!(await feed.locator(":focus").innerText()).includes("Should archived projects"))
    throw new Error("Search jump did not focus the matching message");
  await tab("Workflows").click();
  await content("Workflows")
    .getByRole("button", { name: /Review the project directory/ })
    .waitFor();
  await panel.getByRole("button", { name: "Close sidebar" }).click();
  await feed.getByRole("button", { name: /Review the project directory/ }).click();
  await content("Workflows")
    .getByRole("heading", { name: "Review the project directory" })
    .waitFor();
  if (!(await panel.evaluate((node) => node === document.activeElement)))
    throw new Error("Opening a message reference did not focus the destination");
  await capture("04-workflow-reference", frame);
  await tab("Messages").click();
  await content("Messages").waitFor();

  const fullscreen = frame.getByRole("button", { name: "View Dashboard demo fullscreen" });
  await fullscreen.click();
  await page.setViewportSize({ width: 1024, height: 460 });
  await feed.hover();
  await page.mouse.wheel(0, 180);
  await page.waitForFunction(
    () => document.querySelector(".dashboard-demo [role=log]").scrollTop > 0,
  );
  if ((await page.locator("body").evaluate((body) => body.style.overflow)) !== "hidden")
    throw new Error("Fullscreen demo did not lock page scrolling");
  await page.keyboard.press("Escape");
  await fullscreen.waitFor();
  await fullscreen.click();
  await page.setViewportSize({ width: 600, height: 844 });
  await demo.waitFor({ state: "detached" });
  if (await page.locator("body").evaluate((body) => body.style.overflow))
    throw new Error("Hiding the demo did not restore page scrolling");
  await page.setViewportSize({ width: 760, height: 844 });
  await feed.getByRole("link", { name: /localhost/ }).click();
  await content("Preview").waitFor();
  await panel.getByRole("button", { name: "Close sidebar" }).click();
  await panel.waitFor({ state: "hidden" });
}
