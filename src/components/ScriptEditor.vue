<script setup lang="ts">
// Rhai 脚本编辑器：CodeMirror 6 + 自定义词法高亮 + 后端编译检查。
// 语法检查与保存使用同一套 rhai 编译器，编辑时即时给出第一个错误的位置。
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import { Compartment, EditorState, type Extension, type Text } from '@codemirror/state';
import {
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, indentOnInput, indentUnit } from '@codemirror/language';
import { forceLinting, lintGutter, linter, type Diagnostic } from '@codemirror/lint';
import { rhaiHighlighting, rhaiLanguage } from '../script/rhaiLanguage';
import { validateScript } from '../services/tauri/channelService';
import type { ScriptDiagnostic } from '../types/ipc';

const props = withDefaults(
  defineProps<{
    modelValue: string;
    disabled?: boolean;
  }>(),
  { disabled: false },
);

const emit = defineEmits<{
  (event: 'update:modelValue', value: string): void;
  (event: 'change'): void;
}>();

type CheckStatus = 'idle' | 'checking' | 'ok' | 'error' | 'unavailable';

const hostRef = ref<HTMLElement | null>(null);
const viewRef = shallowRef<EditorView | null>(null);
const status = ref<CheckStatus>('idle');
const statusMessage = ref('');
const editableCompartment = new Compartment();

/** 只接受最后一次检查的结果，避免快速输入时旧结果覆盖新结果。 */
let checkSeq = 0;
const statusText = computed(() => {
  if (status.value === 'checking') {
    return '语法检查中…';
  }
  if (status.value === 'error' || status.value === 'unavailable') {
    return statusMessage.value;
  }
  if (status.value === 'ok') {
    return '语法检查通过';
  }
  return '编辑后自动检查语法';
});

function describeError(value: unknown): string {
  if (value instanceof Error) {
    return value.message;
  }
  if (typeof value === 'string') {
    return value;
  }
  if (value !== null && typeof value === 'object' && 'message' in value) {
    return String((value as { message?: unknown }).message ?? value);
  }
  return '未知错误';
}

/** Rhai 的列号按字符计数，CodeMirror 的偏移按 UTF-16 单元计数。 */
function columnToIndex(text: string, column: number): number {
  let index = 0;
  for (let current = 1; current < column; current += 1) {
    if (index >= text.length) {
      break;
    }
    const codePoint = text.codePointAt(index) ?? 0;
    index += codePoint > 0xffff ? 2 : 1;
  }
  return index;
}

function toDiagnostic(doc: Text, issue: ScriptDiagnostic): Diagnostic {
  const lineNumber = Math.min(Math.max(1, issue.line), doc.lines);
  const line = doc.line(lineNumber);
  let from = line.from + Math.min(columnToIndex(line.text, issue.column), line.length);
  const rest = doc.sliceString(from, line.to);
  const token = /^[A-Za-z0-9_]+/.exec(rest)?.[0] ?? '';
  let to = Math.min(doc.length, from + Math.max(1, token.length));
  if (to <= from) {
    // EOF / 空行上的错误没有可下划线的字符，退一格标在行尾。
    from = Math.max(0, from - 1);
    to = Math.min(doc.length, from + 1);
  }
  return {
    from,
    to,
    severity: 'error',
    message: `第 ${lineNumber} 行第 ${issue.column} 列：${issue.message}`,
  };
}

const themeExtension = EditorView.theme({
  '&': {
    height: '100%',
    backgroundColor: 'var(--color-bg)',
    color: 'var(--color-text)',
  },
  '&.cm-focused': {
    outline: 'none',
  },
  '.cm-scroller': {
    overflow: 'auto',
    fontFamily: 'var(--font-mono)',
    fontSize: 'var(--font-size-caption)',
    lineHeight: '1.55',
  },
  '.cm-content': {
    padding: '6px 0',
    caretColor: 'var(--color-accent)',
  },
  '.cm-gutters': {
    backgroundColor: 'var(--color-bg)',
    border: 'none',
    borderRight: '1px solid var(--color-border)',
    color: 'var(--color-text-muted)',
  },
  '.cm-lineNumbers .cm-gutterElement': {
    padding: '0 8px 0 6px',
  },
  '.cm-activeLine': {
    backgroundColor: 'var(--color-editor-active-line)',
  },
  '.cm-activeLineGutter': {
    backgroundColor: 'transparent',
    color: 'var(--color-text)',
  },
  '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': {
    backgroundColor: 'var(--color-accent-soft)',
  },
  '.cm-cursor, .cm-dropCursor': {
    borderLeftColor: 'var(--color-accent)',
  },
  '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': {
    backgroundColor: 'var(--color-accent-soft)',
    outline: '1px solid var(--color-accent)',
  },
  '.cm-nonmatchingBracket': {
    color: 'var(--color-danger)',
  },
  '.cm-lintRange-error': {
    backgroundImage: 'none',
    textDecoration: 'underline wavy var(--color-danger)',
  },
  '.cm-tooltip': {
    border: '1px solid var(--color-border-strong)',
    backgroundColor: 'var(--color-panel)',
    color: 'var(--color-text)',
    fontFamily: 'var(--font-ui)',
    fontSize: 'var(--font-size-small)',
  },
  '.cm-tooltip.cm-tooltip-lint': {
    padding: '4px 8px',
  },
});

const lintExtension = linter(
  async (view): Promise<Diagnostic[]> => {
    const source = view.state.doc.toString();
    if (source.trim() === '') {
      status.value = 'ok';
      statusMessage.value = '语法检查通过';
      return [];
    }
    const request = ++checkSeq;
    status.value = 'checking';
    try {
      const issue = await validateScript(source);
      if (request !== checkSeq || view.state.doc.toString() !== source) {
        return [];
      }
      const doc = view.state.doc;
      if (issue === null) {
        status.value = 'ok';
        statusMessage.value = '语法检查通过';
        return [];
      }
      status.value = 'error';
      statusMessage.value = `第 ${issue.line} 行第 ${issue.column} 列：${issue.message}`;
      return [toDiagnostic(doc, issue)];
    } catch (error) {
      if (request !== checkSeq) {
        return [];
      }
      status.value = 'unavailable';
      statusMessage.value = `语法检查不可用：${describeError(error)}`;
      return [];
    }
  },
  { delay: 350 },
);

/** 只读 / 可编辑在当前编辑会话内切换，不重建文档和撤销历史。 */
function editableExtensions(disabled: boolean): Extension {
  return [
    EditorState.readOnly.of(disabled),
    EditorView.editable.of(!disabled),
    EditorView.contentAttributes.of({
      'aria-label': 'Rhai 脚本源码',
      'aria-disabled': disabled ? 'true' : 'false',
    }),
  ];
}

function createView(): EditorView {
  return new EditorView({
    state: EditorState.create({
      doc: props.modelValue,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        history(),
        bracketMatching(),
        indentOnInput(),
        indentUnit.of('    '),
        EditorState.tabSize.of(4),
        keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
        rhaiLanguage,
        rhaiHighlighting,
        lintExtension,
        lintGutter(),
        EditorView.lineWrapping,
        themeExtension,
        editableCompartment.of(editableExtensions(props.disabled)),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) {
            return;
          }
          emit('update:modelValue', update.state.doc.toString());
          emit('change');
        }),
      ],
    }),
    parent: hostRef.value ?? undefined,
  });
}

watch(
  () => props.disabled,
  (disabled) => {
    const view = viewRef.value;
    if (!view) {
      return;
    }
    view.dispatch({
      effects: editableCompartment.reconfigure(editableExtensions(disabled)),
    });
  },
);

watch(
  () => props.modelValue,
  (value) => {
    const view = viewRef.value;
    if (!view || view.state.doc.toString() === value) {
      return;
    }
    // 脚本切换时整体重建编辑器：文档和撤销历史一起换掉，避免 Ctrl+Z 把
    // 上一个脚本的内容撤回当前脚本里。
    rebuildView();
  },
);

/** 用当前 `modelValue` 重建编辑器；只在外部换脚本时调用。 */
function rebuildView(): void {
  viewRef.value?.destroy();
  viewRef.value = null;
  if (!hostRef.value) {
    return;
  }
  viewRef.value = createView();
  forceLinting(viewRef.value);
}

onMounted(() => {
  if (!hostRef.value) {
    return;
  }
  const view = createView();
  viewRef.value = view;
  forceLinting(view);
});

onBeforeUnmount(() => {
  viewRef.value?.destroy();
  viewRef.value = null;
});
</script>

<template>
  <div class="script-editor" :class="{ 'is-disabled': disabled }">
    <div ref="hostRef" class="editor-host" />
    <p class="lint-status" :data-state="status" :title="statusText" aria-live="polite">
      <span v-if="status === 'ok'" class="status-dot" aria-hidden="true">●</span>
      <span v-else-if="status === 'error'" class="status-dot" aria-hidden="true">▲</span>
      <span v-else-if="status === 'unavailable'" class="status-dot" aria-hidden="true">!</span>
      {{ statusText }}
    </p>
  </div>
</template>

<style scoped>
.script-editor {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-height: 160px;
  overflow: hidden;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-bg);
}

.script-editor:focus-within {
  border-color: var(--color-accent);
}

.script-editor.is-disabled {
  opacity: 0.7;
}

.editor-host {
  flex: 1 1 auto;
  min-height: 0;
}

.lint-status {
  display: flex;
  align-items: baseline;
  gap: 4px;
  margin: 0;
  padding: 2px var(--space-2);
  overflow: hidden;
  border-top: 1px solid var(--color-border);
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
  line-height: 1.5;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lint-status[data-state='ok'] {
  color: var(--color-success);
}

.lint-status[data-state='error'] {
  color: var(--color-danger);
}

.lint-status[data-state='unavailable'] {
  color: var(--color-warning);
}

.status-dot {
  flex: none;
  font-size: var(--font-size-glyph);
  line-height: 1.5;
}
</style>
