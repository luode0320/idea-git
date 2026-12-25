/** React popups for editor features (list chooser, file preview), rendered as a workbench overlay. */
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import clsx from "clsx";
import {
  HighlightedText,
  Icon,
  IconButton,
  List,
  MenuList,
  PickerPopup,
  Popup,
  Spinner,
  SymbolBadge,
  T,
  firstSelectable,
  fuzzyMatch,
} from "@/ui";
import {
  closePopup,
  useLspPopup,
  type ListPopupItem,
  type ListPreview,
  type LspPopup,
  type PopupPoint,
} from "./popupStore";
import { useFileColors } from "@/workbench/fileColors";
import styles from "./Popups.module.css";
import { tx } from "@/platform/i18n";
import { useRowHeight } from "@/ui/density";
import { screenInsets } from "@/ui/screenInsets";
import { FilePreviewPopup } from "./FilePreviewPopup";
import { useUsagesStatus } from "@/editor/usages/highlight";
export function BulbIcon({ fix }: { fix?: boolean }) {
  return <Icon name={fix ? "bulb-fix" : "bulb"} size={16} className={styles.bulb} />;
}

function ItemIcon({ item }: { item: ListPopupItem }) {
  if (item.symbol) return <SymbolBadge kind={item.symbol} />;
  if (item.icon === "bulb" || item.icon === "bulb-fix") return <BulbIcon fix={item.icon === "bulb-fix"} />;
  if (item.icon) return <Icon name={item.icon} size={14} className={styles.itemIcon} />;
  return <span className={styles.iconSpacer} />;
}

const NO_PREVIEW: ListPreview = { kind: "text", text: "Preview isn't available for this action" };
const PREVIEW_FAILED: ListPreview = { kind: "text", text: "Could not load the preview" };
const SLOW_PREVIEW_MS = 400;

// The preview source is read when the popup renders, e.g. as the selection moves; no need to follow it.
const neverChanges = () => () => {};
const noSource = () => undefined;

/**
 * A box of its own beside the list, so the list's size and place don't depend on it.
 * `busy`: `preview` is still the previous row's, until the selected row's is ready.
 */
function ListPreviewPanel({
  preview,
  busy,
  className,
  themeClasses,
  style,
}: {
  preview: ListPreview | null;
  busy: boolean;
  className?: string;
  themeClasses?: string;
  style: CSSProperties;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (ref.current) ref.current.scrollTop = 0;
  }, [preview]);
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!busy) return;
    const timer = setTimeout(() => setSlow(true), SLOW_PREVIEW_MS);
    return () => {
      clearTimeout(timer);
      setSlow(false);
    };
  }, [busy]);
  // Nothing to show yet: no empty box.
  if (!preview && !slow) return null;
  return (
    <div
      ref={ref}
      className={clsx(styles.previewPanel, className)}
      style={style}
      role="region"
      aria-label={tx("Preview")}
      aria-busy={busy || undefined}
    >
      {slow && (
        <div className={clsx(styles.previewLoading, preview && styles.overPreview)}>
          <Spinner size={12} label={tx("Loading preview…")} />
        </div>
      )}
      {/* The editor theme sets `position`: not on the box placed beside the list. */}
      <div className={clsx(styles.previewContent, themeClasses)}>
        {!preview ? null : preview.kind === "text" ? (
          <div className={styles.previewText}>{tx(preview.text)}</div>
        ) : (
          <pre className={styles.diff}>
            {preview.lines.map((l, i) => (
              <div
                // oxlint-disable-next-line react/no-array-index-key -- diff lines repeat; position is the identity
                key={i}
                className={clsx(styles.diffLine, styles[`diff-${l.kind}`])}
              >
                {l.kind === "gap" ? "⋯" : l.text || " "}
              </div>
            ))}
            {preview.note && <div className={styles.previewText}>{preview.note}</div>}
          </pre>
        )}
      </div>
    </div>
  );
}

const PREVIEW_WIDTH = 420;
const PREVIEW_MIN_WIDTH = 300;
const PREVIEW_MAX_HEIGHT = 300;
/** `--space-1` */
const PREVIEW_GAP = 4;
const MIN_SIDE_BY_SIDE_WIDTH = 660;
const MAX_LIST_ROWS = 12;
/** The popup's header, the space under its rows and its border. */
const LIST_CHROME_HEIGHT = 34;
/** `Popup`'s distance from its anchor and from the window's edges. */
const ANCHOR_OFFSET = 4;
const WINDOW_EDGE = 6;

function usableWindow() {
  const insets = screenInsets();
  return {
    width: window.innerWidth,
    height: window.innerHeight,
    left: insets.left + WINDOW_EDGE,
    top: insets.top + WINDOW_EDGE,
    right: window.innerWidth - insets.right - WINDOW_EDGE,
    bottom: window.innerHeight - insets.bottom - WINDOW_EDGE,
  };
}

/**
 * Where a list popup and its preview go. Independent of the preview shown, so the list never moves:
 * the side of the caret is chosen by the largest sizes both can get.
 */
function previewLayout(
  win: ReturnType<typeof usableWindow>,
  point: PopupPoint,
  list: { width: number; height: number; maxHeight: number },
) {
  const x = Math.max(win.left, Math.min(point.x, win.right - list.width));
  const y = Math.max(win.top, Math.min(point.y, win.bottom));
  const roomRight = win.right - x - list.width - PREVIEW_GAP;
  const roomLeft = x - win.left - PREVIEW_GAP;
  const stacked = win.width <= MIN_SIDE_BY_SIDE_WIDTH || Math.max(roomRight, roomLeft) < PREVIEW_MIN_WIDTH;
  const right = roomRight >= PREVIEW_WIDTH || roomRight >= roomLeft;
  const previewHeight = stacked ? Math.min(PREVIEW_MAX_HEIGHT, 0.4 * win.height) : PREVIEW_MAX_HEIGHT;
  const needed = stacked ? list.maxHeight + PREVIEW_GAP + previewHeight : Math.max(list.maxHeight, previewHeight);
  const roomBelow = win.bottom - y - ANCHOR_OFFSET;
  const roomAbove = y - win.top - ANCHOR_OFFSET;
  const above = roomBelow < needed && roomAbove > roomBelow;
  const room = Math.max(120, above ? roomAbove : roomBelow);
  const listMaxHeight = stacked ? Math.max(room / 2, room - PREVIEW_GAP - 120) : room;
  return {
    above,
    side: stacked ? ("stacked" as const) : right ? ("right" as const) : ("left" as const),
    listMaxHeight,
    previewWidth: stacked ? list.width : Math.min(PREVIEW_WIDTH, right ? roomRight : roomLeft),
    previewMaxHeight: Math.min(
      previewHeight,
      stacked ? room - PREVIEW_GAP - Math.min(list.height, listMaxHeight) : room,
    ),
  };
}

type ListPopupRow =
  | { kind: "action"; item: ListPopupItem; match: number[] | null }
  | { kind: "section"; key: string; label?: string };

const isListSection = (row: ListPopupRow) => row.kind === "section";
const dividerHeight = (row: ListPopupRow) => (row.kind === "section" && !row.label ? 9 : undefined);

function listPopupRows(items: ListPopupItem[], query: string): ListPopupRow[] {
  const rows: ListPopupRow[] = [];
  let previous: string | undefined;
  for (const item of items) {
    const match = query ? fuzzyMatch(item.label, query) : null;
    if (query && match === null) continue;
    const { section } = item;
    if (section?.id !== previous && (section?.label || rows.length)) {
      rows.push({ kind: "section", key: `section:${rows.length}`, label: section?.label });
    }
    rows.push({ kind: "action", item, match });
    previous = section?.id;
  }
  return rows;
}

function ListPopup({ popup }: { popup: Extract<LspPopup, { kind: "list" }> }) {
  const copyPath = popup.layout === "copyPath";
  const [query, setQuery] = useState("");
  const rows = useMemo(() => listPopupRows(popup.items, query), [popup.items, query]);
  const firstEnabled = rows.findIndex((row) => row.kind === "action" && !row.item.disabled);
  const [activeId, setActiveId] = useState<string | null>(null);
  const selected = rows.findIndex((row) => row.kind === "action" && row.item.id === activeId);
  const activeIndex =
    selected >= 0 ? selected : firstEnabled >= 0 ? firstEnabled : firstSelectable(rows, isListSection);
  const activeRow = rows[activeIndex];
  const activeItem = activeRow?.kind === "action" ? activeRow.item : undefined;
  const showIcons = !popup.compact || popup.items.some((item) => item.icon || item.symbol);
  const hasTargets = popup.items.some((item) => item.target);
  const fileColors = useFileColors("navigation");

  // Choosers highlight what the selected row would act on.
  useEffect(() => activeItem?.onActive?.(), [activeItem]);

  const { preview: fetchPreview, previewSource } = popup;
  const previewable =
    !!fetchPreview && !!activeItem && !activeItem.disabled && (popup.hasPreview?.(activeItem) ?? true);
  const source = useSyncExternalStore(neverChanges, previewSource ?? noSource);
  // Keyed by the item, not its id: replaced items may reuse an id for another action.
  const [previews, setPreviews] = useState<ReadonlyMap<ListPopupItem, { data: ListPreview; source: unknown }>>(
    new Map(),
  );
  const cached = activeItem && previews.get(activeItem);
  const cachedPreview = cached && cached.source === source ? cached.data : undefined;
  // The preview panel and the row its content belongs to. Once open it stays until the popup closes.
  const [panel, setPanel] = useState<{ item?: ListPopupItem; data: ListPreview | null } | null>(null);
  if (!panel) {
    if (previewable) setPanel({ item: undefined, data: null });
  } else if (panel.item !== activeItem) {
    if (!activeItem) setPanel({ item: undefined, data: null });
    else if (!previewable) setPanel({ item: activeItem, data: NO_PREVIEW });
    else if (cachedPreview) setPanel({ item: activeItem, data: cachedPreview });
  }
  const [viewport, setViewport] = useState(usableWindow);
  useEffect(() => {
    if (!fetchPreview) return;
    const resize = () => setViewport(usableWindow());
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, [fetchPreview]);
  useEffect(() => {
    if (!fetchPreview || !activeItem || !previewable || cachedPreview) return;
    const ctrl = new AbortController();
    // Moving quickly through the list must not queue a resolve per row.
    const timer = setTimeout(() => {
      const show = (data: ListPreview | null) => {
        if (ctrl.signal.aborted) return;
        if (data) setPreviews((known) => new Map(known).set(activeItem, { data, source }));
        setPanel({ item: activeItem, data: data ?? NO_PREVIEW });
      };
      fetchPreview(activeItem, ctrl.signal).then(
        show,
        () => !ctrl.signal.aborted && setPanel({ item: activeItem, data: PREVIEW_FAILED }),
      );
    }, 120);
    return () => {
      clearTimeout(timer);
      ctrl.abort();
    };
  }, [activeItem, previewable, cachedPreview, fetchPreview, source]);

  const activate = (item: ListPopupItem) => {
    if (item.disabled) return;
    closePopup();
    void item.run();
  };

  // IDEA's right-arrow menu of a row (inspection options of a fix).
  const bodyRef = useRef<HTMLDivElement>(null);
  const [sub, setSub] = useState<{ item: ListPopupItem; anchor: Element } | null>(null);
  const openSub = (item: ListPopupItem, row?: Element | null) => {
    if (!item.submenu?.length || item.disabled || !bodyRef.current) return;
    const anchor = row ?? bodyRef.current.querySelector('[role="option"][aria-selected="true"]') ?? bodyRef.current;
    setSub({ item, anchor });
  };
  const closeSub = () => {
    setSub(null);
    bodyRef.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "ArrowRight" && activeItem?.submenu?.length) {
      e.preventDefault();
      openSub(activeItem);
    } else if (popup.numbered && !query && /^[1-9]$/.test(e.key)) {
      const item = popup.items[Number(e.key) - 1];
      e.preventDefault();
      if (item) activate(item);
    } else if (e.key === "Backspace" && query) {
      setQuery(query.slice(0, -1));
      setActiveId(null);
      e.preventDefault();
    } else if (e.key.length === 1 && !(e.key === " " && !query)) {
      setQuery(query + e.key);
      setActiveId(null);
      e.preventDefault();
    }
  };

  const rowHeight = useRowHeight();
  const height = Math.min(
    MAX_LIST_ROWS * rowHeight,
    rows.reduce((sum, row) => sum + (dividerHeight(row) ?? rowHeight), 0) || rowHeight,
  );
  // Rows are virtualized (absolutely positioned), so size the popup from the content.
  const width = useMemo(() => {
    const chars = Math.max(
      popup.title.length + (popup.pin ? 4 : 0),
      ...popup.items.map(
        (i) =>
          i.label.length +
          (i.leadingDetail?.length ?? 0) +
          (i.preview?.length ?? 0) +
          (i.detail?.length ?? 0) +
          (i.target ? i.target.path.length + (i.target.container?.length ?? 0) + 3 : 0) +
          (i.shortcut?.length ?? 0),
      ),
    );
    const padding = popup.compact ? 44 + (showIcons ? 20 : 0) : 90;
    return Math.min(720, Math.max(popup.compact ? 272 : 320, chars * 7 + padding + (popup.numbered ? 16 : 0)));
  }, [popup, showIcons]);
  // The stylesheet's minimum and maximum width of `.listPopup`.
  const boxWidth = Math.min(Math.max(width, popup.compact ? 0 : 360), 720, 0.9 * viewport.width);
  const layout =
    fetchPreview &&
    previewLayout(viewport, popup.anchor === "center" ? { x: (viewport.width - boxWidth) / 2, y: 0 } : popup.anchor, {
      width: boxWidth,
      height: height + LIST_CHROME_HEIGHT,
      maxHeight: MAX_LIST_ROWS * rowHeight + LIST_CHROME_HEIGHT,
    });
  const leadingDetailChars = Math.max(0, ...popup.items.map((item) => item.leadingDetail?.length ?? 0));
  const popupSize = {
    ...(!copyPath && { width }),
    ...(layout && { maxHeight: layout.listMaxHeight }),
    "--list-leading-detail-width": `${leadingDetailChars + 1}ch`,
  } as CSSProperties;
  const indexOf = (item: ListPopupItem) => popup.items.indexOf(item);
  return (
    <Popup
      open
      anchor={popup.anchor}
      placement={layout?.above ? "top-start" : undefined}
      onClose={closePopup}
      aria-label={popup.title}
      resizable={copyPath ? "both" : undefined}
      className={clsx(
        styles.listPopup,
        hasTargets && styles.targetPopup,
        copyPath && styles.copyPathPopup,
        popup.compact && styles.compactListPopup,
        layout && styles.withPreview,
        popup.anchor === "center" && styles.centeredList,
      )}
      style={popupSize}
    >
      <div className={styles.listMain} data-testid="list-popup" aria-busy={popup.busy || undefined}>
        <div className={styles.listHeader}>
          <span className={styles.listTitle}>{popup.title}</span>
          {popup.busy && <Spinner size={12} />}
          {query && <span className={styles.query}>{query}</span>}
          {popup.pin && (
            <IconButton
              icon="pin"
              size="small"
              title={popup.pin.label}
              onClick={() => {
                const run = popup.pin!.run;
                closePopup();
                run();
              }}
            />
          )}
        </div>
        <div ref={bodyRef} onKeyDown={onKeyDown} className={styles.listBody} style={{ height }}>
          <List
            items={rows}
            getKey={(row) => (row.kind === "section" ? row.key : row.item.id)}
            isSection={isListSection}
            sectionHeightOf={dividerHeight}
            renderSection={(row) =>
              row.kind === "section" && row.label ? <T>{row.label}</T> : <span className={styles.listDivider} />
            }
            activeIndex={activeIndex}
            onActiveChange={(index) => {
              const row = rows[index];
              setActiveId(row?.kind === "action" ? row.item.id : null);
            }}
            hoverSelects
            autoFocus
            aria-label={popup.title}
            rowTint={(row) =>
              fileColors && row.kind === "action" && row.item.location ? fileColors(row.item.location.path) : undefined
            }
            onActivate={(row) => row.kind === "action" && activate(row.item)}
            empty={
              popup.busy ? (
                <span className={styles.empty}>
                  <T>Computing…</T>
                </span>
              ) : (
                <span className={styles.empty}>
                  <T>Nothing matches</T>
                </span>
              )
            }
            renderItem={(row) => {
              if (row.kind !== "action") return null;
              const { item, match } = row;
              const n = popup.numbered && !query ? indexOf(item) + 1 : 0;
              const name = <HighlightedText className={styles.label} text={item.label} indices={match} tone="accent" />;
              const shortcut = item.shortcut && <span className={styles.shortcut}>{item.shortcut}</span>;
              return (
                <div
                  className={clsx(styles.item, item.disabled && styles.disabled, item.emphasis && styles.emphasis)}
                  title={item.disabled ?? undefined}
                  data-testid="list-popup-item"
                  data-path={item.location?.path}
                  data-line={item.location?.line}
                >
                  {leadingDetailChars > 0 && (
                    <span className={styles.leadingDetail} title={item.leadingDetail}>
                      {item.leadingDetail}
                    </span>
                  )}
                  {popup.numbered && <span className={styles.mnemonic}>{n > 0 && n <= 9 ? n : ""}</span>}
                  {showIcons && <ItemIcon item={item} />}
                  {item.target ? (
                    <span className={styles.targetIdentity}>
                      {name}
                      {item.target.container && (
                        <span className={styles.targetContainer} title={item.target.container}>
                          ({item.target.container})
                        </span>
                      )}
                    </span>
                  ) : (
                    name
                  )}
                  {copyPath && shortcut}
                  {item.preview && (
                    <span className={styles.preview} title={item.preview}>
                      {copyPath ? <bdi>{item.preview}</bdi> : item.preview}
                    </span>
                  )}
                  {!item.target && !copyPath && <span className={styles.spacer} />}
                  {item.target && (
                    <span className={styles.targetPath} title={item.target.path}>
                      <bdi>{item.target.path}</bdi>
                    </span>
                  )}
                  {item.detail && <span className={styles.detail}>{item.detail}</span>}
                  {!copyPath && shortcut}
                  {item.submenu?.length ? (
                    <button
                      type="button"
                      tabIndex={-1}
                      className={styles.subArrow}
                      aria-label={`${item.label} options`}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={(e) => {
                        e.stopPropagation();
                        openSub(item, e.currentTarget.closest('[role="option"]'));
                      }}
                    >
                      <Icon name="chevron-right" size={14} />
                    </button>
                  ) : null}
                </div>
              );
            }}
          />
        </div>
      </div>
      {panel && layout && (
        <ListPreviewPanel
          preview={panel.data}
          busy={panel.item !== activeItem}
          className={clsx(styles[`preview-${layout.side}`], layout.above && styles.previewAbove)}
          themeClasses={popup.themeClasses}
          style={{ width: layout.previewWidth, maxHeight: layout.previewMaxHeight }}
        />
      )}
      {sub?.item.submenu && (
        <PickerPopup
          phoneView="actions"
          open
          aria-label={sub.item.label}
          anchor={sub.anchor}
          placement="right-start"
          offset={2}
          role="presentation"
          autoFocus={false}
          onClose={closeSub}
          className={styles.subMenu}
        >
          <MenuList items={sub.item.submenu} aria-label={sub.item.label} onDone={closePopup} onCloseLevel={closeSub} />
        </PickerPopup>
      )}
    </Popup>
  );
}

/** Overlay host: renders the current popup, if any. */
export function LspPopups() {
  const popup = useLspPopup((s) => s.popup);
  const seq = useLspPopup((s) => s.seq);
  if (!popup) return null;
  switch (popup.kind) {
    case "list":
      return <ListPopup key={seq} popup={popup} />;
    case "filePreview":
      return <FilePreviewPopup key={seq} popup={popup} />;
  }
}

/** 状态栏文本：快捷键高亮使用处时显示“找到多少处使用处”（3 usages of 'x' found…）。 */
export function UsagesStatus() {
  const text = useUsagesStatus((s) => s.text);
  if (!text) return null;
  return (
    <span className={styles.statusMessage} role="status" title={text}>
      {text}
    </span>
  );
}
