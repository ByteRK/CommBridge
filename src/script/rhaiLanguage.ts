// Rhai 语法高亮：CodeMirror 6 的轻量 StreamLanguage。
// 只做词法着色，真正的语法检查由后端 rhai 编译器完成（见 ScriptEditor.vue）。

import {
  HighlightStyle,
  LanguageSupport,
  StreamLanguage,
  syntaxHighlighting,
  type StreamParser,
  type StringStream,
} from '@codemirror/language';
import { tags } from '@lezer/highlight';

/** Rhai 保留字（语句关键字 + 内置函数名，与 rhai 1.x tokenizer 对齐）。 */
const KEYWORDS = new Set([
  '_',
  'as',
  'async',
  'await',
  'break',
  'call',
  'case',
  'catch',
  'const',
  'continue',
  'curry',
  'debug',
  'default',
  'do',
  'else',
  'eval',
  'exit',
  'export',
  'false',
  'Fn',
  'fn',
  'for',
  'go',
  'goto',
  'if',
  'import',
  'in',
  'is',
  'is_def_fn',
  'is_def_var',
  'is_shared',
  'let',
  'loop',
  'match',
  'module',
  'new',
  'nil',
  'null',
  'package',
  'print',
  'private',
  'protected',
  'public',
  'return',
  'shared',
  'spawn',
  'static',
  'super',
  'switch',
  'sync',
  'this',
  'thread',
  'throw',
  'true',
  'try',
  'type_of',
  'until',
  'use',
  'var',
  'void',
  'while',
  'with',
  'yield',
]);

/** 布尔 / 空值用单独颜色，和关键字区分。 */
const BOOLEANS = new Set(['true', 'false']);
const NULLS = new Set(['null', 'nil']);

/** CommBridge 注入的发送脚本 API，着色为内置函数。 */
const BUILTINS = new Set([
  'send',
  'send_to',
  'send_hex',
  'send_hex_to',
  'send_text',
  'send_text_to',
  'match_prefix',
  'match_exact',
  'contains_hex',
  'state_set',
  'state_get',
  'state_remove',
  'log',
  'now_ms',
]);

interface RhaiState {
  /** 未闭合的嵌套块注释层数。 */
  blockDepth: number;
  /** 刚读到 `fn`，下一个标识符是函数名。 */
  expectFunctionName: boolean;
}

const NUMBER_PATTERN =
  /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*\.?[\d_]*(?:[eE][+-]?\d+)?)/;
const IDENTIFIER_PATTERN = /^[A-Za-z_][A-Za-z0-9_]*/;
const OPERATOR_PATTERN =
  /^(?:\.\.=|\*\*=|\*\*|<<=?|>>=?|==|!=|<=|>=|&&|\|\||\.\.|[+\-*/%<>=!&|^~]=?)/;
const PUNCTUATION_PATTERN = /^[{}()[\];,.:]/;

/** 读取一个带引号的字符串（含反引号插值串），返回结束后的 token 类型。 */
function readQuoted(stream: StringStream, quote: string): string {
  stream.next();
  let escaped = false;
  while (!stream.eol()) {
    const character = stream.next();
    if (escaped) {
      escaped = false;
      continue;
    }
    if (character === '\\') {
      escaped = true;
      continue;
    }
    if (character === quote) {
      break;
    }
  }
  return 'string';
}

const rhaiParser: StreamParser<RhaiState> = {
  name: 'rhai',
  startState: () => ({ blockDepth: 0, expectFunctionName: false }),
  token(stream, state) {
    if (state.blockDepth > 0) {
      if (stream.match('/*')) {
        state.blockDepth += 1;
      } else if (stream.match('*/')) {
        state.blockDepth -= 1;
      } else {
        stream.next();
      }
      return 'comment';
    }

    if (stream.eatSpace()) {
      return null;
    }

    if (stream.match('//')) {
      state.expectFunctionName = false;
      stream.skipToEnd();
      return 'comment';
    }
    if (stream.match('/*')) {
      state.expectFunctionName = false;
      state.blockDepth = 1;
      return 'comment';
    }

    const quote = stream.peek();
    if (quote === '"' || quote === "'" || quote === '`') {
      state.expectFunctionName = false;
      return readQuoted(stream, quote);
    }

    if (stream.match(NUMBER_PATTERN)) {
      state.expectFunctionName = false;
      return 'number';
    }

    if (stream.match(IDENTIFIER_PATTERN)) {
      const word = stream.current();
      const expectingName = state.expectFunctionName;
      state.expectFunctionName = false;
      if (expectingName) {
        return 'def';
      }
      if (BOOLEANS.has(word) || NULLS.has(word)) {
        return 'atom';
      }
      if (KEYWORDS.has(word)) {
        state.expectFunctionName = word === 'fn';
        return 'keyword';
      }
      if (BUILTINS.has(word)) {
        return 'builtin';
      }
      return 'variable';
    }

    state.expectFunctionName = false;
    if (stream.match(OPERATOR_PATTERN)) {
      return 'operator';
    }
    if (stream.match(PUNCTUATION_PATTERN)) {
      return 'punctuation';
    }
    stream.next();
    return null;
  },
  languageData: {
    commentTokens: { line: '//', block: { open: '/*', close: '*/' } },
    indentOnInput: /^\s*[}\])]$/,
  },
};

export const rhaiLanguage = new LanguageSupport(StreamLanguage.define(rhaiParser));

/** 颜色全部来自设计变量，深浅主题切换时无需重建编辑器。 */
export const rhaiHighlighting = syntaxHighlighting(
  HighlightStyle.define([
    {
      tag: [tags.keyword, tags.controlKeyword, tags.moduleKeyword],
      color: 'var(--color-syntax-keyword)',
    },
    { tag: [tags.bool, tags.atom], color: 'var(--color-syntax-bool)' },
    { tag: [tags.number], color: 'var(--color-syntax-number)' },
    { tag: [tags.string, tags.special(tags.string)], color: 'var(--color-syntax-string)' },
    { tag: [tags.comment], color: 'var(--color-syntax-comment)', fontStyle: 'italic' },
    { tag: [tags.operator, tags.operatorKeyword], color: 'var(--color-syntax-operator)' },
    { tag: [tags.punctuation, tags.bracket], color: 'var(--color-syntax-punctuation)' },
    { tag: [tags.variableName], color: 'var(--color-syntax-variable)' },
    {
      tag: [tags.definition(tags.variableName), tags.function(tags.variableName)],
      color: 'var(--color-syntax-function)',
    },
    { tag: [tags.standard(tags.variableName)], color: 'var(--color-syntax-builtin)' },
    { tag: [tags.typeName], color: 'var(--color-syntax-type)' },
    { tag: [tags.invalid], color: 'var(--color-syntax-invalid)' },
  ]),
);
