// HEX 发送框的展示层格式化：不改变字节内容，只统一大写与空格分隔。

/** 每字节空格分隔、字母大写；保留原有换行行结构。 */
export function formatHexText(raw: string): string {
  return raw
    .split('\n')
    .map((line) => {
      const compact = line.replace(/\s+/g, '').toUpperCase();
      if (compact.length === 0) {
        return '';
      }
      const groups: string[] = [];
      for (let index = 0; index < compact.length; index += 2) {
        groups.push(compact.slice(index, index + 2));
      }
      return groups.join(' ');
    })
    .join('\n');
}

/**
 * 格式化只会压缩空白并插入分隔空格，不会增删非空白字符；因此用“光标左侧
 * 非空白字符数”做映射，即使输入了非法字符也不会错位。
 */
export function countSignificantCharsBefore(text: string, caret: number): number {
  const head = text.slice(0, Math.max(0, caret));
  let count = 0;
  for (const character of head) {
    if (!/\s/.test(character)) {
      count += 1;
    }
  }
  return count;
}

/** 格式化后第 N 个非空白字符之后的位置；N 为 0 时回到行首。 */
export function caretAfterSignificantChars(formatted: string, significantCount: number): number {
  if (significantCount <= 0) {
    return 0;
  }
  let seen = 0;
  for (let index = 0; index < formatted.length; index += 1) {
    if (!/\s/.test(formatted[index] ?? '')) {
      seen += 1;
      if (seen >= significantCount) {
        return index + 1;
      }
    }
  }
  return formatted.length;
}
