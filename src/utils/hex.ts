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

/** 是否含 HEX 草稿不允许的字符：只接受 0-9 / a-f / A-F 与空白。 */
export function hasNonHexCharacters(text: string): boolean {
  return /[^0-9a-fA-F\s]/.test(text);
}

/** 光标前的保留结构：有效字符数与换行数（其余空白会被格式化丢弃）。 */
interface HexTokenCounts {
  chars: number;
  breaks: number;
}

function countTokensBefore(text: string, caret: number): HexTokenCounts {
  const end = Math.max(0, Math.min(caret, text.length));
  let chars = 0;
  let breaks = 0;
  for (let index = 0; index < end; index += 1) {
    const character = text[index] ?? '';
    if (character === '\n') {
      breaks += 1;
    } else if (!/\s/.test(character)) {
      chars += 1;
    }
  }
  return { chars, breaks };
}

/**
 * 格式化文本中第 `chars` 个非空白字符、第 `breaks` 个换行之后的位置。
 * 两个计数分别映射，因此行尾换行不会被“吸附”回上一行行末。
 */
function caretForTokens(formatted: string, tokens: HexTokenCounts): number {
  if (tokens.chars <= 0 && tokens.breaks <= 0) {
    return 0;
  }
  let chars = 0;
  let breaks = 0;
  for (let index = 0; index < formatted.length; index += 1) {
    const character = formatted[index] ?? '';
    if (character === '\n') {
      breaks += 1;
    } else if (character !== ' ') {
      chars += 1;
    }
    if (chars >= tokens.chars && breaks >= tokens.breaks) {
      return index + 1;
    }
  }
  return formatted.length;
}

export interface HexDraft {
  text: string;
  selectionStart: number;
  selectionEnd: number;
}

/**
 * 格式化 HEX 草稿并映射选区。
 *
 * 旧实现只按“光标左侧非空白字符数”定位，会把换行后的光标拉回上一行
 * 行尾：连续回车时换行堆在末尾却无法用退格删除。这里把换行也作为
 * 保留结构单独计数，回车/退格/粘贴多行都能落在正确位置。
 */
export function formatHexDraft(raw: string, start: number, end = start): HexDraft {
  const text = formatHexText(raw);
  const from = caretForTokens(text, countTokensBefore(raw, start));
  const to = caretForTokens(text, countTokensBefore(raw, end));
  return {
    text,
    selectionStart: Math.min(from, to),
    selectionEnd: Math.max(from, to),
  };
}
