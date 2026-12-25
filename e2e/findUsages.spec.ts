import type { EditorView } from "@codemirror/view";
import type { Page } from "@playwright/test";
import { expect, stubDesktop, test } from "./fixtures";

const APP = "/dev/acme-api/foo.ts";
const USE = "/dev/acme-api/use.ts";
const APP_TEXT = "function foo() {}\n\nfoo();\n";
const USE_TEXT = "foo();\nfoo();\n";

/** 安装编辑器与语言服务器桩：点 foo 声明返回自身定义，查使用处返回 use.ts 两行。 */
async function stubUsages(page: Page) {
  await page.evaluate(
    async ({ app, use, appText, useText }) => {
      const files: Record<string, string> = { [app]: appText, [use]: useText };
      const h = window.__ipc.handlers;
      h.fs_probe = ({ path }) => {
        const text = files[path as string];
        return text === undefined ? null : { size: text.length, binary: false, tooLarge: false };
      };
      h.fs_read_text = ({ path }) => {
        const text = files[path as string];
        if (text === undefined) throw { kind: "notFound", message: "not found", data: null };
        return text;
      };
      h.lsp_definition = () => [{ path: app, range: { start: { line: 0, col: 9 }, end: { line: 0, col: 12 } } }];
      h.lsp_references = () => [
        { path: use, range: { start: { line: 0, col: 0 }, end: { line: 0, col: 3 } } },
        { path: use, range: { start: { line: 1, col: 0 }, end: { line: 1, col: 3 } } },
      ];
      h.lsp_document_highlights = () => [
        { range: { start: { line: 0, col: 9 }, end: { line: 0, col: 12 } }, kind: "text" },
        { range: { start: { line: 2, col: 0 }, end: { line: 2, col: 3 } }, kind: "read" },
      ];
      const service = "/src/workbench/contributions.ts";
      await (await import(/* @vite-ignore */ service)).editorService().openFile(app);
    },
    { app: APP, use: USE, appText: APP_TEXT, useText: USE_TEXT },
  );
}

/** 取 foo 标识符中心的屏幕坐标，用于带修饰键点击声明。 */
async function fooPoint(page: Page): Promise<{ x: number; y: number }> {
  return page
    .locator(".cm-content")
    .first()
    .evaluate((el) => {
      const view = (el as HTMLElement & { cmTile: { view: EditorView } }).cmTile.view;
      const rect = view.coordsAtPos(10)!;
      return { x: (rect.left + rect.right) / 2, y: (rect.top + rect.bottom) / 2 };
    });
}

test("clicking a declaration shows usages and opens the chosen usage", async ({ workbench: page }) => {
  await stubDesktop(page);
  await stubUsages(page);
  await expect(page.locator(".cm-content").first()).toBeVisible();

  const point = await fooPoint(page);
  await page.mouse.move(point.x, point.y);
  await page.keyboard.down("Meta");
  await page.mouse.down();
  await page.mouse.up();
  await page.keyboard.up("Meta");

  const popup = page.getByRole("dialog", { name: "Usages", exact: true });
  await expect(popup).toBeVisible();
  await expect(popup.getByRole("option")).toHaveCount(2);
  await expect(popup.getByTestId("usage-row").first()).toContainText("use.ts");

  await popup.getByRole("option").first().click();
  await expect(popup).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "use.ts" })).toBeVisible();
});

test("Alt+F7 lists usages in the Find Usages tool window", async ({ workbench: page }) => {
  await stubDesktop(page);
  await stubUsages(page);
  await page.locator(".cm-content").first().click();
  await page.keyboard.press("Alt+F7");

  const view = page.getByRole("region", { name: "Find Usages", exact: true });
  await expect(view).toBeVisible();
  const tree = view.getByRole("tree", { name: "Usages", exact: true });
  await expect(tree.getByText("use.ts", { exact: true })).toBeVisible();
  await expect(view.locator("mark")).toHaveCount(2);
});

test("Meta+Shift+F7 highlights usages and shows the count in the status bar", async ({ workbench: page }) => {
  await stubDesktop(page);
  await stubUsages(page);
  const content = page.locator(".cm-content").first();
  await expect(content).toBeVisible();
  // 浏览器内存储项目给新文件生成的是占位注释；换成夹具源码，让两处高亮区间都落在有效文档上。
  await content.evaluate((el, text) => {
    const view = (el as HTMLElement & { cmTile: { view: EditorView } }).cmTile.view;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
  }, APP_TEXT);
  const point = await fooPoint(page);
  await page.mouse.click(point.x, point.y);
  await expect(page.locator(".cm-lsp-occurrence")).toHaveCount(2);

  await page.keyboard.press("Meta+Shift+F7");
  await expect(page.getByText("2 usages of 'foo' found", { exact: false })).toBeVisible();
  await expect(page.locator(".cm-lsp-occurrence")).toHaveCount(2);

  await page.keyboard.press("Escape");
  await expect(page.locator(".cm-lsp-occurrence")).toHaveCount(0);
  await expect(page.getByText("2 usages of 'foo' found", { exact: false })).toHaveCount(0);
});
