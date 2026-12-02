// Run on the English homepage with playwright-cli run-code --filename tests/browser/dashboard-demo.js
// oxlint-disable-next-line no-unused-vars -- playwright-cli supplies the page.
async function verifyDashboardDemo(page) {
  const demo = page.locator(".dashboard-demo");
  const window = page.locator(".dashboard-preview .window");
  const tab = (name) => demo.getByRole("tab", { name, exact: true });
  await page.setViewportSize({ width: 1440, height: 900 });
  const internalScroller = demo.getByRole("log", { name: "Messages" });

  async function expectWheelRoute(destination) {
    await window.scrollIntoViewIfNeeded();
    await internalScroller.evaluate((node) => (node.scrollTop = 0));
    const pageScroll = await page.evaluate(() => scrollY);
    const box = await internalScroller.boundingBox();
    if (!box) throw new Error("Dashboard demo is not visible");
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.wheel(0, 160);
    await page.waitForTimeout(100);
    const pageMoved = (await page.evaluate(() => scrollY)) > pageScroll;
    const demoMoved = (await internalScroller.evaluate((node) => node.scrollTop)) > 0;
    if (destination === "page" && (!pageMoved || demoMoved))
      throw new Error("Wheel over inactive demo did not scroll only the page");
    if (destination === "demo" && (pageMoved || !demoMoved))
      throw new Error("Wheel over active demo did not scroll only its content");
  }

  async function expectSeparateButtons(first, second, state) {
    const [firstBox, secondBox] = await Promise.all([first.boundingBox(), second.boundingBox()]);
    if (!firstBox || !secondBox)
      throw new Error(`Missing a visible button while the sidebar is ${state}`);
    const overlap =
      firstBox.x < secondBox.x + secondBox.width &&
      firstBox.x + firstBox.width > secondBox.x &&
      firstBox.y < secondBox.y + secondBox.height &&
      firstBox.y + firstBox.height > secondBox.y;
    if (overlap)
      throw new Error(`Fullscreen and sidebar buttons overlap while the sidebar is ${state}`);
  }

  await expectWheelRoute("page");
  await window.dispatchEvent("pointerdown", {
    pointerType: "touch",
    pointerId: 1,
    clientX: 100,
    clientY: 100,
  });
  await window.dispatchEvent("pointerup", {
    pointerType: "touch",
    pointerId: 1,
    clientX: 100,
    clientY: 150,
  });
  await expectWheelRoute("page");
  await window.dispatchEvent("pointerdown", {
    pointerType: "touch",
    pointerId: 2,
    clientX: 100,
    clientY: 100,
  });
  await window.dispatchEvent("pointerup", {
    pointerType: "touch",
    pointerId: 2,
    clientX: 104,
    clientY: 104,
  });
  await expectWheelRoute("demo");
  await page.getByRole("heading", { name: /Your device/ }).click();

  await page.getByRole("link", { name: "GitHub", exact: true }).first().focus();
  await page.keyboard.press("Tab");
  if (!(await window.evaluate((node) => node === document.activeElement)))
    throw new Error("Tabbing into the demo did not activate its window");
  await expectWheelRoute("demo");
  await demo.getByRole("button", { name: "Sidebar device" }).click();
  const deviceMenu = page.locator(".dashboard-demo-portal:visible");
  await deviceMenu.waitFor();
  await page.keyboard.press("Escape");
  await deviceMenu.waitFor({ state: "hidden" });
  await expectWheelRoute("demo");
  await page.getByRole("heading", { name: /Your device/ }).click();
  await expectWheelRoute("page");

  const fullscreen = page.getByRole("button", {
    name: "View Dashboard demo fullscreen",
  });
  await fullscreen.click();
  const exitFullscreen = page.getByRole("button", { name: "Exit fullscreen" });
  const sidebarToggle = demo.getByRole("button", { name: /^Sidebar(?:,|$)/ });
  await expectSeparateButtons(exitFullscreen, sidebarToggle, "open");
  await sidebarToggle.click();
  await expectSeparateButtons(exitFullscreen, sidebarToggle, "closed");
  await expectWheelRoute("demo");
  if ((await page.locator("body").evaluate((body) => body.style.overflow)) !== "hidden")
    throw new Error("Fullscreen demo did not lock body scrolling");
  await page.keyboard.press("Escape");
  await fullscreen.waitFor();
  if (await page.locator("body").evaluate((body) => body.style.overflow))
    throw new Error("Fullscreen demo did not restore body scrolling");
  await fullscreen.click();
  await exitFullscreen.click();
  await fullscreen.waitFor();
  await demo.getByRole("button", { name: /Add settings API endpoints/ }).click();
  const notes = demo.getByRole("button", { name: "Preview api-review.md" }).first();
  await notes.click();
  const panel = demo.getByRole("complementary", { name: "Sidebar" }).last();
  if (!(await panel.evaluate((node) => node === document.activeElement)))
    throw new Error("Opening the sidebar did not focus its panel");
  await tab("Source").click();
  await demo.getByRole("button", { name: "Close file" }).click();
  await demo
    .getByRole("region", { name: "Recently opened" })
    .getByRole("button", { name: "Preview api-review.md" })
    .click();
  await demo.getByRole("heading", { name: /API review/ }).waitFor();
  await tab("Git").click();
  await demo.getByText("Changes", { exact: false }).first().waitFor();
  await page.keyboard.press("Escape");
  await tab("Git").waitFor({ state: "hidden" });

  await demo.getByRole("button", { name: /Build the settings page/ }).click();
  await demo.getByRole("link", { name: /localhost:5173/ }).click();
  const address = demo.getByRole("textbox", { name: "Preview address" });
  await address.fill("https://example.org/settings");
  await address.press("Enter");
  if ((await address.getAttribute("aria-invalid")) !== "true")
    throw new Error("Accepted a different origin");
  await address.fill("/settings");
  await address.press("Enter");
  await demo.locator(".atlas .panel").first().waitFor();
  await address.press("Control+k");
  const menu = demo.getByRole("dialog", { name: "Command menu" });
  await menu.waitFor();
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "hidden" });
  await tab("Files").click();
  await tab("Preview").click();
  if ((await address.inputValue()) !== "http://localhost:5173/settings")
    throw new Error("Lost preview address");

  await page.setViewportSize({ width: 390, height: 844 });
  await demo.getByRole("button", { name: "Back", exact: true }).click();
  await demo.getByRole("link", { name: /localhost:5173/ }).click();
  const browserTab = demo.getByRole("region", { name: /Browser tab:/ });
  await browserTab.waitFor();
  await page.keyboard.press("Control+k");
  await menu.waitFor();
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "hidden" });
  await browserTab.getByRole("button", { name: "Close tab and return to the Dashboard" }).click();
  await browserTab.waitFor({ state: "hidden" });
  await demo.getByRole("link", { name: /localhost:5173/ }).waitFor();
}
