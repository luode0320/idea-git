/**
 * Show Usages 弹窗：光标旁列出光标处符号的使用处，支持输入筛选、代码预览列与条目跳转。
 *
 * 移植旧弹窗的结构与快捷键行为；访问过滤与库范围筛选不在本裁剪分支后端能力内。
 */
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { create } from "zustand";
import { EditorState, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import clsx from "clsx";
import { codePreviewExtensions, openCodeLocation } from "@/editor/api";
import { disambiguateTitles } from "@/editor/core/model/tabTitles";
import {
  Icon,
  IconButton,
  List,
  Popup,
  Spinner,
  SplitGroup,
  SplitHandle,
  SplitPanel,
  fileIconName,
  listNavigate,
} from "@/ui";
import { useRowHeight } from "@/ui/density";
import { shortcutLabel } from "@/platform/keymap";
import { tx } from "@/platform/i18n";
import { basename } from "@/platform/project";
import { UsagePreview } from "./UsagePreview";
import {
  dismissUsagesPopup,
  openInFindUsagesToolWindow,
  readFileLines,
  trimPreview,
  usageCount,
  useUsagesPopup,
  type Usage,
} from "./usages";
import { SCREEN_PADDING, fitWidth, getPreferredBounds, visibleRowCount } from "./usagesPopupSize";
import styles from "./UsagesPopup.module.css";

const ROW = 24;
const MIN_WIDTH = 360;
const MIN_HEIGHT = 160;
const MAX_WIDTH = 720;
/** 标题栏、分隔线与行区上下内边距的固定高度。 */
const CHROME_HEIGHT = 56;
/** 打开代码预览时的最小高度。 */
const PREVIEW_MIN_HEIGHT = 240;

const PREVIEW_KEY = "openidea.usages.popupPreview.v1";

function loadPreviewOption(): boolean {
  try {
    return localStorage.getItem(PREVIEW_KEY) === "true";
  } catch {
    return false;
  }
}

/** 弹窗代码预览列的开关（记住上次选择）。 */
export const useUsagesPopupPreview = create<{ preview: boolean }>(() => ({ preview: loadPreviewOption() }));

/** 设置弹窗代码预览列的开关并持久化。 */
export function setUsagesPopupPreview(preview: boolean) {
  useUsagesPopupPreview.setState({ preview });
  try {
    localStorage.setItem(PREVIEW_KEY, String(preview));
  } catch {
    // 存储不可用：开关只在本次弹窗有效。
  }
}

/** 按输入文本过滤使用处：匹配文件名或行文本（忽略大小写）。 */
export function filterUsages(items: readonly Usage[], filter: string): Usage[] {
  const q = filter.trim().toLowerCase();
  if (!q) return items as Usage[];
  return items.filter((u) => u.text.toLowerCase().includes(q) || basename(u.path).toLowerCase().includes(q));
}

/** 按结果、视口与预览开关计算弹窗的初始宽高。 */
function popupSize(
  all: readonly Usage[],
  symbol: string | null,
  rowHeight: number,
  preview: boolean,
): { w: number; h: number } {
  const chars = Math.max(
    symbol ? symbol.length + 24 : 6,
    ...all.map((u) => basename(u.path).length + trimPreview(u).text.length + 12),
  );
  const width = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, chars * 7 + 120));
  const available = Math.max(1, window.innerHeight - 2 * SCREEN_PADDING);
  const bounds = getPreferredBounds({
    visibleRows: visibleRowCount(all.length, preview),
    modelRows: all.length,
    rowHeight,
    minHeight: preview ? PREVIEW_MIN_HEIGHT : CHROME_HEIGHT,
    rowPadding: 4,
    availableHeight: available,
  });
  return {
    w: fitWidth(width, window.innerWidth),
    h: Math.min(available, Math.max(preview ? PREVIEW_MIN_HEIGHT : MIN_HEIGHT, bounds.height)),
  };
}

/** 弹窗入口：未打开时不渲染内容。 */
export function UsagesPopup() {
  const open = useUsagesPopup((s) => s.open);
  return open ? <UsagesPopupInner /> : null;
}

function UsagesPopupInner() {
  const { anchor, symbol, groups, loading } = useUsagesPopup();
  const preview = useUsagesPopupPreview((s) => s.preview);
  const rowHeight = useRowHeight(ROW);
  const all = useMemo<Usage[]>(() => groups.flatMap((g) => g.usages), [groups]);
  const directories = useMemo(
    () =>
      disambiguateTitles(
        groups.map((g) => g.path),
        basename,
      ),
    [groups],
  );
  const [filter, setFilter] = useState("");
  const items = useMemo(() => filterUsages(all, filter), [all, filter]);
  const [active, setActive] = useState(0);
  const current = Math.max(0, Math.min(active, items.length - 1));
  const total = usageCount(groups);
  const size = useMemo(() => popupSize(all, symbol, rowHeight, preview), [all, symbol, rowHeight, preview]);

  const pick = (u: Usage | undefined) => {
    if (!u) return;
    dismissUsagesPopup();
    void openCodeLocation(u.path, { line: u.line, col: u.col });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape" && e.target instanceof Element && e.target.closest('button, [role="separator"]')) return;
    const next = listNavigate(e.key, { items, active: current, wrap: true, pageSize: 10 });
    if (next !== null) {
      e.preventDefault();
      setActive(next);
      return;
    }
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if (e.key === "Enter") {
      e.preventDefault();
      pick(items[current]);
    } else if (e.key === "Escape" && filter) {
      // 第一次 Esc 清掉筛选，再按一次关闭弹窗。
      e.preventDefault();
      e.stopPropagation();
      setFilter("");
      setActive(0);
    } else if (e.key === "Backspace" && filter) {
      e.preventDefault();
      setFilter((f) => f.slice(0, -1));
      setActive(0);
    } else if (plain && e.key.length === 1 && (filter || e.key !== " ")) {
      e.preventDefault();
      setFilter((f) => f + e.key);
      setActive(0);
    }
  };

  return (
    <Popup
      open
      anchor={anchor}
      offset={0}
      fitToScreen
      restoreFocus={false}
      onClose={() => dismissUsagesPopup()}
      aria-label={tx("Usages")}
      className={styles.popup}
      style={{ width: size.w, height: size.h }}
      draggable
      resizable="both"
      minWidth={MIN_WIDTH}
      minHeight={MIN_HEIGHT}
    >
      <div
        className={styles.focus}
        tabIndex={0}
        data-autofocus
        data-testid="usages-popup"
        data-loading={loading}
        data-total={total}
        onKeyDown={onKeyDown}
      >
        <div className={styles.header} data-popup-drag>
          <span className={styles.title}>
            <span className={styles.titleLabel}>{symbol ? tx`Usages of ${symbol}` : tx("Usages")}</span>{" "}
            {(total > 0 || !loading) && (
              <span className={styles.count}>
                {filter || items.length !== total ? tx`${items.length} of ${total} found` : tx`${total} found`}
              </span>
            )}
          </span>
          <div className={styles.actions}>
            {loading && <Spinner size={16} variant="spokes" />}
            {filter && (
              <span className={styles.filter} role="status">
                {filter}
              </span>
            )}
            <IconButton
              icon="preview-details"
              size="small"
              title="Show Preview"
              pressed={preview}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setUsagesPopupPreview(!preview)}
            />
            <IconButton
              icon="open-in-tool-window"
              size="small"
              title="Open in Find Tool Window"
              shortcut={shortcutLabel("find.usages")}
              onClick={() => openInFindUsagesToolWindow()}
            />
          </div>
        </div>
        <div className={styles.body}>
          <SplitGroup
            orientation="vertical"
            className={styles.split}
            storageKey={preview ? "openidea.usages.popupSplit.v1" : undefined}
            defaultLayout={preview ? { usages: 60, preview: 40 } : { usages: 100 }}
          >
            <SplitPanel id="usages" minSize={Math.min(rowHeight, 24)}>
              <div className={styles.listBody}>
                <List
                  items={items}
                  getKey={(u) => `${u.path}:${u.line}:${u.col}:${u.endCol}`}
                  activeIndex={current}
                  onActiveChange={setActive}
                  focusable={false}
                  hoverSelects
                  rowHeight={rowHeight}
                  aria-label={tx("Usages")}
                  onActivate={pick}
                  empty={
                    <div className={styles.empty}>
                      {filter
                        ? tx`Nothing matches '${filter}'`
                        : loading
                          ? tx("Searching for usages…")
                          : tx("No usages found")}
                    </div>
                  }
                  renderItem={(u) => (
                    <div className={styles.row} data-testid="usage-row" data-path={u.path} data-line={u.line}>
                      <span className={styles.file} title={u.path}>
                        <Icon name={fileIconName(basename(u.path), u.path)} size={16} className={styles.icon} />
                        <span className={styles.fileName}>{basename(u.path)}</span>
                        {directories.has(u.path) && <span className={styles.directory}>{directories.get(u.path)}</span>}
                      </span>
                      <span className={styles.line}>{u.line + 1}</span>
                      <UsagePreview usage={u} />
                    </div>
                  )}
                />
              </div>
            </SplitPanel>
            {preview && (
              <>
                <SplitHandle className={styles.previewDivider} aria-label={tx("Resize usages preview")} />
                <SplitPanel id="preview" minSize="25%">
                  <UsageCodePreview usage={items[current] ?? null} />
                </SplitPanel>
              </>
            )}
          </SplitGroup>
        </div>
      </div>
    </Popup>
  );
}

const setMark = StateEffect.define<{ from: number; to: number } | null>();
const usageMark = Decoration.mark({ class: styles.previewMatch });
const usageLine = Decoration.line({ class: styles.previewLine });
const marks = StateField.define({
  create: () => Decoration.none,
  update(value, tr) {
    for (const e of tr.effects) {
      if (!e.is(setMark)) continue;
      if (!e.value) return Decoration.none;
      const line = tr.state.doc.lineAt(e.value.from);
      const ranges = [usageLine.range(line.from)];
      if (e.value.to > e.value.from) ranges.push(usageMark.range(e.value.from, e.value.to));
      return Decoration.set(ranges);
    }
    return value.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});

/** 只读编辑器：显示使用处所在文件，并把使用处所在行与区间标记出来。 */
function UsageCodePreview({ usage }: { usage: Usage | null }) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const [loaded, setLoaded] = useState<string | null>(null);

  useEffect(() => {
    if (!host.current) return;
    const v = new EditorView({
      parent: host.current,
      state: EditorState.create({ extensions: [marks] }),
    });
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
    };
  }, []);

  const path = usage?.path ?? null;
  useEffect(() => {
    if (!path) return;
    let alive = true;
    // 稍作防抖：在列表里快速移动时不会加载每个文件。
    const t = setTimeout(() => {
      void Promise.all([readFileLines(path), codePreviewExtensions(path)]).then(([lines, extensions]) => {
        if (!alive || !view.current) return;
        view.current.setState(EditorState.create({ doc: (lines ?? []).join("\n"), extensions: [extensions, marks] }));
        setLoaded(path);
      });
    }, 60);
    return () => {
      alive = false;
      clearTimeout(t);
    };
  }, [path]);

  useEffect(() => {
    const v = view.current;
    if (!v || !usage || loaded !== usage.path) return;
    const doc = v.state.doc;
    if (usage.line >= doc.lines) return;
    const line = doc.line(usage.line + 1);
    const from = line.from + Math.min(usage.col, line.length);
    const to = line.from + Math.min(usage.endCol, line.length);
    v.dispatch({ effects: [setMark.of({ from, to }), EditorView.scrollIntoView(from, { y: "center" })] });
  }, [usage, loaded]);

  return (
    <div className={styles.preview} data-usages-preview role="region" aria-label={tx("Preview")}>
      <div ref={host} className={clsx(styles.previewEditor, loaded !== path && styles.previewHidden)} />
    </div>
  );
}
