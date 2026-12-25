/** Find Usages 工具窗口：按文件分组显示使用处，含多标签、预览、导出、排除与点击定位。 */
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import clsx from "clsx";
import { openCodeLocation } from "@/editor/api";
import { useFileTabSize } from "@/editor/core/fileTabSize";
import { previewColors } from "@/editor/lineTokens";
import {
  EmptyState,
  Icon,
  IconButton,
  SourcePreview,
  SplitGroup,
  SplitHandle,
  SplitPanel,
  Spinner,
  Tabs,
  Tree,
  fileIconName,
  showContextMenu,
  type TreeHandle,
  type TreeRowState,
  T,
} from "@/ui";
import { useEditorPrefs } from "@/platform/editorSettings";
import { BUNDLED_MONO_FAMILY, monoFontFamily } from "@/platform/fonts";
import { tx, useTx } from "@/platform/i18n";
import { shortcutLabel } from "@/platform/keymap";
import { basename, relativeDir, useProject } from "@/platform/project";
import { useOccurrenceNavigator } from "@/workbench/contributions";
import { UsagePreview } from "./UsagePreview";
import { exportUsagesToTextFile, usageTabLabel } from "./report";
import {
  activeUsageSearch,
  closeUsageTab,
  pinUsageTab,
  previewText,
  setExcludedUsages,
  toggleExcludedUsages,
  usageCount,
  usageKey,
  useExcludedFor,
  useUsages,
  useUsagesOptions,
  type Usage,
  type UsageGroup,
} from "./usages";
import styles from "./UsagesView.module.css";

type Node =
  | { kind: "summary"; key: string }
  | { kind: "file"; key: string; group: UsageGroup }
  | { kind: "usage"; key: string; usage: Usage };

const SUMMARY_KEY = "\u0000summary";

/** 排除键对应的使用处集合里是否有该键。 */
const isExcludedKey = (excluded: ReadonlySet<string>, u: Usage) => excluded.has(usageKey(u));

/** 一个节点下的全部使用处（使用处节点就是它自己）。 */
function nodeUsages(n: Node, files: readonly Node[]): Usage[] {
  if (n.kind === "usage") return [n.usage];
  if (n.kind === "file") return n.group.usages;
  return files.flatMap((f) => (f.kind === "file" ? f.group.usages : []));
}

function openUsage(u: Usage, focus: boolean) {
  void openCodeLocation(u.path, { line: u.line, col: u.col }, { focus });
}

/** 工具窗口标头：每次检索一个内容标签页（可关闭、固定与右键菜单）。 */
export function UsagesTabs() {
  const translate = useTx();
  const tabs = useUsages((s) => s.tabs);
  const search = useUsages(activeUsageSearch);
  if (!search) return null;
  return (
    <Tabs
      variant="compact"
      className={styles.tabs}
      aria-label="Usage searches"
      items={tabs.map((t) => ({
        id: String(t.id),
        label: usageTabLabel(t, (text) => translate(text)),
        verbatim: true,
        closable: true,
        pinned: t.pinned,
      }))}
      activeId={String(search.id)}
      onSelect={(id) => useUsages.setState({ active: Number(id) })}
      onClose={(id) => closeUsageTab(Number(id))}
      onTogglePin={(id) => {
        const t = tabs.find((x) => x.id === Number(id));
        if (t) pinUsageTab(t.id, !t.pinned);
      }}
      onContextMenu={(id, e) => {
        const t = tabs.find((x) => x.id === Number(id));
        if (!t) return;
        // IDEA 的内容标签页菜单。
        showContextMenu(e, [
          { id: "close", label: "Close Tab", run: () => closeUsageTab(t.id) },
          { id: "closeAll", label: "Close All Tabs", run: () => tabs.forEach((o) => closeUsageTab(o.id)) },
          {
            id: "closeOthers",
            label: "Close Other Tabs",
            disabled: tabs.length < 2,
            run: () => tabs.forEach((o) => o.id !== t.id && closeUsageTab(o.id)),
          },
          { kind: "separator" },
          { id: "pin", label: t.pinned ? "Unpin Tab" : "Pin Tab", run: () => pinUsageTab(t.id, !t.pinned) },
        ]);
      }}
    />
  );
}

/** 工具窗口内容：没有检索时给出使用提示，有结果时显示分组树、工具栏与预览窗格。 */
export function UsagesView() {
  const search = useUsages(activeUsageSearch);
  const root = useProject((s) => s.project?.root ?? "");
  const searchId = search?.id ?? null;
  const excluded = useExcludedFor(searchId);
  const [collapsed, setCollapsed] = useState<{ id: number | null; keys: ReadonlySet<string> }>({
    id: null,
    keys: new Set(),
  });
  const files = useMemo<Node[]>(
    () => (search?.groups ?? []).map((group) => ({ kind: "file" as const, key: group.path, group })),
    [search?.groups],
  );
  const roots = useMemo<Node[]>(
    () => (files.length ? [{ kind: "summary" as const, key: SUMMARY_KEY }] : []),
    [files.length],
  );
  const expanded = useMemo(() => {
    const hidden = collapsed.id === searchId ? collapsed.keys : new Set<string>();
    return new Set([SUMMARY_KEY, ...files.map((r) => r.key)].filter((k) => !hidden.has(k)));
  }, [files, collapsed, searchId]);
  const getChildren = useCallback(
    (n: Node): Node[] | undefined =>
      n.kind === "summary"
        ? files
        : n.kind === "file"
          ? n.group.usages.map((u) => ({ kind: "usage" as const, key: usageKey(u), usage: u }) as Node)
          : undefined,
    [files],
  );
  const tree = useRef<TreeHandle>(null);
  const [lead, setLead] = useState<Node | null>(null);

  useOccurrenceNavigator("usages", (dir, focus) => {
    const step = tree.current?.selectOccurrence(dir);
    const n = step?.node as Node | undefined;
    if (!step || n?.kind !== "usage") return null;
    openUsage(n.usage, focus);
    return step;
  });

  if (!search)
    return (
      <EmptyState>
        <T>Use Find Usages (Alt+F7) on a symbol to see its usages here</T>
      </EmptyState>
    );

  const total = usageCount(search.groups);
  const visibleLead =
    lead?.kind === "usage"
      ? files.some((f) => f.kind === "file" && f.group.usages.some((u) => usageKey(u) === lead.key))
        ? lead
        : null
      : lead?.kind === "file"
        ? (files.find((f) => f.key === lead.key) ?? null)
        : roots.length
          ? lead
          : null;
  const setAll = (collapse: boolean) =>
    setCollapsed({ id: search.id, keys: collapse ? new Set(files.map((f) => f.key)) : new Set() });

  const exclude = () => {
    if (!visibleLead) return;
    const next = toggleExcludedUsages(excluded, nodeUsages(visibleLead, files));
    setExcludedUsages(search.id, next);
    // 排除后移到下一条使用处，与 IDEA 一致。
    if (next.size > excluded.size) tree.current?.selectOccurrence(1, { skipSubtree: true });
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if ((e.key === "Backspace" || e.key === "Delete") && !e.metaKey && !e.altKey && !e.ctrlKey) {
      e.preventDefault();
      exclude();
    }
  };
  const isExcluded = (n: Node) => nodeUsages(n, files).every((u) => isExcludedKey(excluded, u));

  const renderNode = (n: Node, _state: TreeRowState) => {
    if (n.kind === "summary")
      return (
        <span className={styles.row}>
          <span className={styles.groupLabel}>
            <T>Found usages</T>
          </span>
          <span className={styles.count}>
            {total} {tx(total === 1 ? "result" : "results")}
          </span>
        </span>
      );
    if (n.kind === "file") {
      const path = n.group.path;
      return (
        <span className={clsx(styles.row, isExcluded(n) && styles.excluded)}>
          <Icon name={fileIconName(basename(path), path)} size={16} className={styles.icon} />
          <span className={styles.file} title={path}>
            {basename(path)}
          </span>
          <span className={styles.directory} title={path}>
            {relativeDir(root, path)}
          </span>
          <span className={styles.count}>
            {n.group.usages.length} {tx(n.group.usages.length === 1 ? "usage" : "usages")}
          </span>
        </span>
      );
    }
    return (
      <span className={clsx(styles.row, styles.occurrence, excluded.has(usageKey(n.usage)) && styles.excluded)}>
        <span className={styles.line}>{n.usage.line + 1}</span>
        <UsagePreview usage={n.usage} inheritFont excluded={excluded.has(usageKey(n.usage))} />
      </span>
    );
  };

  return (
    <div className={styles.view}>
      <div className={styles.toolbar} role="toolbar" aria-orientation="vertical" aria-label={tx("Usages actions")}>
        <IconButton
          icon="refresh"
          title={tx("Rerun Find Usages")}
          size="small"
          iconSize={16}
          shortcut={shortcutLabel("usages.rerun")}
          disabled={!search.rerun}
          onClick={() => search.rerun?.()}
        />
        <span className={styles.toolbarSep} />
        <IconButton icon="arrow-up" action="navigate.prevOccurrence" size="small" iconSize={16} />
        <IconButton icon="arrow-down" action="navigate.nextOccurrence" size="small" iconSize={16} />
        <span className={styles.toolbarSep} />
        <IconButton icon="expand-all" title="Expand All" size="small" iconSize={16} onClick={() => setAll(false)} />
        <IconButton icon="collapse-all" title="Collapse All" size="small" iconSize={16} onClick={() => setAll(true)} />
        <span className={styles.toolbarSep} />
        <IconButton
          icon="export"
          title="Export to Text File…"
          size="small"
          iconSize={16}
          disabled={search.loading || files.every(isExcluded)}
          onClick={() => void exportUsagesToTextFile()}
        />
      </div>
      <div className={styles.body} onKeyDown={onKeyDown}>
        {(search.loading || search.error) && (
          <div className={styles.summary} role="status" aria-live="polite">
            {search.loading ? (
              <>
                <Spinner size={16} variant="spokes" /> {tx("Searching for usages…")}
              </>
            ) : (
              <span className={styles.error}>{search.error}</span>
            )}
          </div>
        )}
        <UsagesSplit preview={<UsagesPreview node={visibleLead} />}>
          <Tree<Node>
            key={String(search.id)}
            aria-label={tx("Usages")}
            handleRef={tree}
            roots={roots}
            getKey={(n) => n.key}
            getLabel={(n) =>
              n.kind === "summary"
                ? tx("Found usages")
                : n.kind === "file"
                  ? basename(n.group.path)
                  : n.usage.text.trim()
            }
            getChildren={getChildren}
            isExpandable={(n) => n.kind !== "usage"}
            isOccurrence={(n) => n.kind === "usage" && !excluded.has(n.key)}
            expanded={expanded}
            onExpandedChange={(next) =>
              setCollapsed({
                id: search.id,
                keys: new Set([SUMMARY_KEY, ...files.map((f) => f.key)].filter((k) => !next.has(k))),
              })
            }
            renderNode={renderNode}
            multiSelect={false}
            onSelectionChange={(_sel, node) => setLead(node)}
            onContextMenu={(n, _sel, e) => {
              if (!n) return;
              showContextMenu(e, [
                {
                  id: "exclude",
                  label: isExcluded(n) ? "Include" : "Exclude",
                  shortcut: "⌫",
                  run: () => {
                    setLead(n);
                    setExcludedUsages(search.id, toggleExcludedUsages(excluded, nodeUsages(n, files)));
                  },
                },
              ]);
            }}
            onActivate={(n) => {
              const u = n.kind === "usage" ? n.usage : n.kind === "file" ? n.group.usages[0] : undefined;
              if (u) openUsage(u, true);
            }}
            empty={!search.loading && !search.error ? <EmptyState>{tx("No usages found")}</EmptyState> : undefined}
          />
        </UsagesSplit>
      </div>
    </div>
  );
}

const DEFAULT_PREVIEW_LAYOUT = { usages: 50, preview: 50 };

function UsagesSplit({ preview, children }: { preview: ReactNode; children: ReactNode }) {
  const show = useUsagesOptions((s) => s.preview);
  const frame = useRef<HTMLDivElement>(null);
  const [stacked, setStacked] = useState(false);
  useLayoutEffect(() => {
    const el = frame.current;
    if (!show || !el) return;
    const measure = () => setStacked(el.clientWidth < 580);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [show]);
  if (!show) return children;
  return (
    <div ref={frame} className={styles.splitFrame}>
      <SplitGroup
        orientation={stacked ? "vertical" : "horizontal"}
        id="usages-preview-split"
        storageKey={stacked ? "openidea.usages.previewSplit.vertical" : "openidea.usages.previewSplit"}
        defaultLayout={DEFAULT_PREVIEW_LAYOUT}
      >
        <SplitPanel id="usages" minSize={stacked ? "30%" : 160} className={styles.panel}>
          {children}
        </SplitPanel>
        <SplitHandle />
        <SplitPanel id="preview" minSize={stacked ? "30%" : 160} className={styles.panel}>
          {preview}
        </SplitPanel>
      </SplitGroup>
    </div>
  );
}

function UsagesPreview({ node }: { node: Node | null }) {
  const usage = node?.kind === "usage" ? node.usage : node?.kind === "file" ? (node.group.usages[0] ?? null) : null;
  const search = useUsages(activeUsageSearch);
  const settings = useProject((s) => s.settings?.editor);
  const { fallbackFont } = useEditorPrefs();
  const family = settings?.fontFamily;
  const fontFamily =
    (family && family !== BUNDLED_MONO_FAMILY) || fallbackFont.trim()
      ? monoFontFamily(family, fallbackFont, "var(--font-mono)")
      : undefined;
  const highlights = useMemo(() => {
    const group = usage && search?.groups.find((g) => g.path === usage.path);
    return (group?.usages ?? []).map((u) => ({ line: u.line, ranges: [[u.col, u.endCol] as const] }));
  }, [usage, search?.groups]);
  const tabSize = useFileTabSize(usage?.path ?? null);
  return (
    <div
      className={styles.sourcePreview}
      style={{
        fontFamily,
        fontSize: settings?.fontSize ?? undefined,
        lineHeight: settings?.lineHeight != null ? `${settings.lineHeight}px` : undefined,
      }}
    >
      <SourcePreview
        path={usage?.path ?? null}
        line={usage?.line ?? 0}
        highlights={highlights}
        load={previewText}
        colorize={previewColors}
        editorLayout
        tabSize={tabSize}
        className={styles.sourceText}
      />
    </div>
  );
}
