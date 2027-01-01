import { test, expect } from "@playwright/test";

test.describe("ClipCast visual and interaction acceptance", () => {
  test("settings desktop defaults to English and supports language switching", async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== "desktop", "desktop-only settings pass");
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Listening status" })).toBeVisible();
    await expect(page.getByText("Connected · 192.168.1.24:48620")).toBeVisible();
    await expect(page.getByRole("complementary", { name: "Live preview" })).toBeVisible();
    await expect(page.locator(".brand-slogan")).toHaveText("Copy once, Share across your LAN");
    await expect(
      page.getByRole("complementary", { name: "Live preview" }).getByText("Thought you might find this useful."),
    ).toBeVisible();
    await page.screenshot({ path: "qa/settings-desktop.png", fullPage: true });

    const headerLanguage = page.locator(".header-language");
    await expect(headerLanguage.locator("option")).toHaveCount(12);
    await headerLanguage.selectOption("zh-CN");
    await expect(page.getByRole("heading", { name: "监听状态" })).toBeVisible();
    await expect(page.locator(".brand-slogan")).toHaveText("一次复制，内网即达。");
    await expect(
      page.getByRole("complementary", { name: "实时预览" }).getByText("觉得这个你可能用得上。"),
    ).toBeVisible();
    await headerLanguage.selectOption("ja");
    await expect(page.getByRole("heading", { name: "待機状態" })).toBeVisible();
    await headerLanguage.selectOption("es");
    await expect(page.getByRole("heading", { name: "Estado de escucha" })).toBeVisible();
    await headerLanguage.selectOption("fr");
    await expect(page.getByRole("heading", { name: "État de l’écoute" })).toBeVisible();
    await headerLanguage.selectOption("de");
    await expect(page.getByRole("heading", { name: "Empfangsstatus" })).toBeVisible();
    await headerLanguage.selectOption("ru");
    await expect(page.getByRole("heading", { name: "Состояние приёма" })).toBeVisible();
    await headerLanguage.selectOption("ko");
    await expect(page.getByRole("heading", { name: "수신 상태" })).toBeVisible();
    await headerLanguage.selectOption("ar");
    await expect(page.getByRole("heading", { name: "حالة الاستقبال" })).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
    await headerLanguage.selectOption("en");

    await page.getByRole("button", { name: "Appearance", exact: true }).click();
    await page.getByLabel("Nickname").fill("Test User");
    await page.getByLabel("Signature").fill("Every idea arrives faster.");
    await page.getByRole("button", { name: "Sunset" }).click();
    await expect(page.getByRole("complementary", { name: "Live preview" }).getByText("Test User")).toBeVisible();
    await expect(
      page.getByRole("complementary", { name: "Live preview" }).getByText("Every idea arrives faster."),
    ).toBeVisible();

    // Save button removed: changes auto-save after a short debounce.
    await expect(page.getByText("Changes saved")).toBeVisible({ timeout: 5000 });
    await page.getByRole("button", { name: "Links", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Links", exact: true })).toBeVisible();
    await expect(page.getByText("shared-notes.md")).toBeVisible();
  });

  test("share route without preview flag is not served mock content", async ({ page }) => {
    await page.goto("/share/demo-text");
    await expect(page.getByRole("heading", { name: "Link unavailable" })).toBeVisible();
    await expect(page.getByText("shared-notes.md")).toHaveCount(0);
  });

  test("text receiver renders code and copy action", async ({ page }) => {
    await page.goto("/share/demo-text?preview=1");
    await expect(page.getByRole("heading", { name: "shared-notes.md" })).toBeVisible();
    await expect(page.locator(".receiver-sender-copy")).toContainText("Thought you might find this useful.");
    await expect(page.getByText("function receive()", { exact: false })).toBeVisible();
    await expect(page.getByRole("button", { name: "Copy" })).toBeVisible();
    await expect(page.getByRole("tab")).toHaveCount(0);
    await expect(page.getByRole("button", { name: /image/i })).toHaveCount(0);
    await page.screenshot({ path: "qa/receiver-text.png", fullPage: true });

    await expect(page.locator(".receiver-language")).toHaveCount(0);
  });

  test("files receiver renders gallery and folder browser", async ({ page }) => {
    await page.goto("/share/demo-folder?preview=1");
    await expect(page.getByRole("heading", { name: "project-assets" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Shared content" })).toBeVisible();
    await expect(page.getByText("README.md")).toBeVisible();
    await page.getByText("README.md").click();
    await expect(page.getByText("ClipCast folder preview")).toBeVisible();
    await page.getByText("images", { exact: true }).click();
    await expect(page.getByText("1.jpg")).toBeVisible();
    await page.getByText("1.jpg", { exact: true }).click();
    await expect(page.locator(".folder-preview-image")).toBeVisible();
    await page.locator(".folder-preview-image").click();
    await expect(page.locator(".lightbox")).toBeVisible();
    await page.locator(".lightbox-tool--icon").click();
    await page.screenshot({ path: "qa/receiver-files.png", fullPage: true });
  });

  test("single images use large contain preview with lightbox zoom and navigation", async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== "desktop", "desktop image-quality pass");
    await page.goto("/share/demo-image?preview=1");
    await expect(page.locator(".gallery-grid--single")).toBeVisible();
    const imageBox = await page.locator(".gallery-grid--single .gallery-image-wrap img").boundingBox();
    expect(imageBox?.width ?? 0).toBeGreaterThan(500);
    await page.locator(".gallery-grid--single .gallery-item").click();
    await expect(page.locator(".lightbox")).toBeVisible();
    await expect(page.getByRole("link", { name: "Open link" })).toBeVisible();
    await page.screenshot({ path: "qa/receiver-image-lightbox.png", fullPage: true });
    await page.getByRole("button", { name: "100%" }).click();
    await expect(page.locator(".lightbox-image--actual")).toBeVisible();
    await page.getByRole("button", { name: "Preview", exact: true }).click();

    await page.goto("/share/demo-files?preview=1");
    await expect(page.locator(".gallery-grid--many")).toBeVisible();
    await expect(page.locator(".gallery-item")).toHaveCount(3);
    await page.locator(".gallery-item").first().click();
    await expect(page.getByRole("button", { name: "Previous image" })).toBeVisible();
    await page.getByRole("button", { name: "Next image" }).click();
    await expect(page.locator(".lightbox-title")).toHaveText("2.jpg");
  });

  test("receiver responsive layout has no horizontal overflow", async ({ page }, testInfo) => {
    await page.goto("/share/demo-text?preview=1");
    await expect(page.getByRole("heading", { name: "shared-notes.md" })).toBeVisible();
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(overflow).toBeLessThanOrEqual(1);
    if (testInfo.project.name === "mobile") {
      await page.screenshot({ path: "qa/receiver-mobile.png", fullPage: true });
    }
  });
});
