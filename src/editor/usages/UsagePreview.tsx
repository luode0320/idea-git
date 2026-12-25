/** 使用处行的代码预览：按文件语法着色，并标出使用处所在列区间。 */
import clsx from "clsx";
import { tokenSpans, useLineTokens } from "@/editor/lineTokens";
import { trimPreview, type Usage } from "./usages";
import styles from "./UsagePreview.module.css";

/** 行预览：去掉前导空白后显示文本，并把匹配区间标为 mark。 */
export function UsagePreview({
  usage,
  excluded = false,
  inheritFont = false,
}: {
  usage: Usage;
  excluded?: boolean;
  inheritFont?: boolean;
}) {
  const { text, textCol, from, to } = trimPreview(usage);
  const tokens = useLineTokens({ path: usage.path, line: usage.line, col: textCol }, text);
  return (
    <span className={clsx(styles.preview, inheritFont && styles.inherit, excluded && styles.excluded)}>
      {tokenSpans(text, 0, from, tokens, "b:")}
      <mark className={styles.match}>{text.slice(from, to)}</mark>
      {tokenSpans(text, to, text.length, tokens, "a:")}
    </span>
  );
}
