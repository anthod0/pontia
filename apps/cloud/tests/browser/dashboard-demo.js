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

  const internalFocus = await frame.evaluateHandle((node) => {
    const targets = [];
    node.addEventListener("focusin", (event) => {
      if (event.target !== node) targets.push(event.target.tagName);
    });
    return targets;
  });

  async function checkWindowFocus() {
    const targets = await internalFocus.jsonValue();
    if (targets.length) throw new Error("Internal controls took focus: " + targets.join(", "));
    const invalid = await frame
      .locator(
        'button:not([tabindex="-1"]), a:not([tabindex="-1"]), input:not([tabindex="-1"]), textarea:not([tabindex="-1"]), select:not([tabindex="-1"]), [tabindex]:not([tabindex="-1"])',
      )
      .evaluateAll((nodes) => nodes.map((node) => node.outerHTML));
    if (invalid.length) throw new Error("Focusable demo control: " + invalid.join(", "));
    if (!(await frame.evaluate((node) => document.activeElement === node)))
      throw new Error("Interaction lost demo window focus");
  }
  async function checkJump(text) {
    const visible = await feed
      .locator("[data-message][data-highlighted]")
      .filter({ hasText: text })
      .first()
      .evaluate((node) => {
        const row = node.getBoundingClientRect();
        const log = node.closest("[role=log]").getBoundingClientRect();
        return row.bottom > log.top && row.top < log.bottom;
      });
    if (!visible) throw new Error("Jump did not reveal " + text);
    await checkWindowFocus();
  }

  async function selectThread(name) {
    const row = nav.getByRole("button", { name, exact: false });
    const previous = await feed.innerText();
    await row.click();
    await checkWindowFocus();
    if (
      (await row.getAttribute("aria-current")) !== "page" ||
      previous === (await feed.innerText())
    )
      throw new Error("Conversation selection did not change the message stream");
  }

  await content("Messages").waitFor();
  const toggle = frame.locator(".fullscreen-toggle");
  const covered = await toggle.evaluate((button) => {
    const header = document.querySelector(".site-header-bar");
    const y = header.getBoundingClientRect().height / 2;
    const rect = button.getBoundingClientRect();
    window.scrollBy({ top: rect.top + rect.height / 2 - y, behavior: "instant" });
    return header.contains(document.elementFromPoint(rect.left + rect.width / 2, y));
  });
  if (!covered) throw new Error("Fullscreen button appeared above the sticky header");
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
  await checkWindowFocus();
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
  if (await frame.evaluate((node) => node.contains(document.activeElement)))
    throw new Error("Escape left focus inside the demo");
  const escapedY = await wheelOverFeed();
  await page.waitForFunction((y) => scrollY > y, escapedY);
  await feed.evaluate((node) => (node.scrollTop = 0));
  await capture("01-bot-messages", frame);
  await panel.getByRole("tab", { name: /Bookmarks/ }).click();
  await content("Messages")
    .getByText(/# ?Keyboard navigation/)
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
  await checkWindowFocus();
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
  await feed.getByRole("button", { name: "More actions" }).last().click();
  await feed.getByRole("menuitem", { name: "Context" }).click();
  await content("Context")
    .getByText(/Should archived projects/)
    .waitFor();
  await content("Context").getByRole("button", { name: "Show", exact: true }).first().click();
  await checkJump("ready for Friday");
  await tab("Search").click();
  const search = content("Search");
  await checkWindowFocus();
  await search.getByRole("button", { name: /Should archived projects/ }).click();
  await checkJump("Should archived projects");
  await tab("Workflows").click();
  await content("Workflows")
    .getByRole("button", { name: /Review the project directory/ })
    .waitFor();
  await panel.getByRole("button", { name: "Close sidebar" }).click();
  await feed.getByRole("button", { name: /Review the project directory/ }).click();
  await content("Workflows")
    .getByRole("heading", { name: "Review the project directory" })
    .waitFor();
  await checkWindowFocus();
  await capture("04-workflow-reference", frame);
  await tab("Messages").click();
  await content("Messages").waitFor();

  const fullscreen = frame.getByRole("button", { name: "View Dashboard demo fullscreen" });
  await fullscreen.click();
  if (!(await frame.evaluate((node) => node.contains(document.elementFromPoint(20, 20)))))
    throw new Error("Fullscreen demo did not cover the sticky header");
  await checkWindowFocus();
  const marked = content("Messages").locator("article").first();
  const labels = await marked.getByRole("button").allTextContents();
  if (labels.slice(1, -1).join(",") !== "Mark done,Reply,Show,Context,Quote,Copy")
    throw new Error("Wide Messages action order changed");
  await marked.getByRole("button", { name: "Show more" }).click();
  await marked.getByRole("button", { name: "Show less" }).click();
  const topicTodo = content("Messages").locator("article").filter({ hasText: "keep the owner" });
  await topicTodo.getByRole("button", { name: "Context", exact: true }).click();
  const context = content("Context");
  await context.locator('[aria-current="true"]').filter({ hasText: "keep the owner" }).waitFor();
  await context.getByText(/Name, owner and next milestone/).waitFor();
  await feed.getByText(/Should archived projects/).waitFor();
  await capture("context", frame);
  await tab("Messages").click();
  await topicTodo.getByRole("button", { name: /in chat$/ }).click();
  await checkJump("keep the owner");
  await capture("locate", frame);
  await feed.locator("[data-highlighted]").waitFor({ state: "detached" });
  await selectThread("Atlas");
  await page.setViewportSize({ width: 1024, height: 460 });
  await marked.getByRole("button", { name: "More actions" }).click();
  const overflow = marked.getByRole("menu", { name: "More actions" });
  await overflow.waitFor();
  if ((await overflow.getByRole("menuitem").allTextContents()).join(",") !== "Context,Quote,Copy")
    throw new Error("Narrow Messages overflow must contain only the hidden actions");
  await checkWindowFocus();
  await capture("overflow", frame);
  await overflow.getByRole("menuitem", { name: "Context" }).click();
  await content("Context")
    .locator('[aria-current="true"]')
    .filter({ hasText: "Should archived projects" })
    .waitFor();
  await capture("overflow-context", frame);
  await checkWindowFocus();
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
  await checkWindowFocus();
  await page.setViewportSize({ width: 600, height: 844 });
  await demo.waitFor({ state: "detached" });
  if (await page.locator("body").evaluate((body) => body.style.overflow))
    throw new Error("Hiding the demo did not restore page scrolling");
  await page.setViewportSize({ width: 760, height: 844 });
  await feed.getByRole("link", { name: /localhost/ }).click();
  await content("Preview").waitFor();
  await checkWindowFocus();
  await panel.getByRole("button", { name: "Close sidebar" }).click();
  await panel.waitFor({ state: "hidden" });
  await checkWindowFocus();
  await page.keyboard.press("Tab");
  if (await frame.evaluate((node) => node.contains(document.activeElement)))
    throw new Error("Tab entered a demo control");
}
