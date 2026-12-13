import type { Paragraph } from './paragraph';

export type Markdown = { action: 'markdown'; marker: string; start: number; end: number };
export type Shortcut = { raw: string; apply: () => void };

const blocks = new Map(
  Object.entries({
    '# ': 'heading1',
    '## ': 'heading2',
    '### ': 'heading3',
    '#### ': 'heading4',
    '- ': 'bullet',
    '+ ': 'bullet',
    '* ': 'bullet',
    '1. ': 'numbered',
    '1) ': 'numbered',
    '> ': 'quote',
    '[] ': 'checklist',
    '[ ] ': 'checklist',
    '[x] ': 'checklist',
    '[X] ': 'checklist',
  }),
);
const inline = Object.entries({
  '**': 'bold',
  __: 'bold',
  '~~': 'strike',
  '*': 'italic',
  _: 'italic',
  '`': 'code',
});

// 키보드로 마지막 기호를 직접 입력할 때만 처리한다. 붙여넣기·조합·원격 갱신은 그대로 둔다.
export function bindMarkdown(
  p: Paragraph,
  issue: (op: Markdown, shortcut: Shortcut) => boolean | undefined,
) {
  p.view.dom.addEventListener(
    'beforeinput',
    (e) => {
      if (
        e.inputType !== 'insertText' ||
        !e.cancelable ||
        e.isComposing ||
        p.composing ||
        p.leaf ||
        !p.view.editable ||
        !e.data ||
        e.data.length !== 1 ||
        !' *_~`'.includes(e.data)
      )
        return;
      const { state } = p.view,
        { selection } = state;
      if (!selection.empty) return;
      const end = selection.from;
      if (e.data === ' ' && end > 5) return;
      const before = p.text.slice(0, end - 1) + e.data;
      function trigger(marker: string, start: number, apply: () => void) {
        const raw = before + p.text.slice(end - 1);
        if (new TextEncoder().encode(raw).length > 65536) return;
        if (issue({ action: 'markdown', marker, start, end }, { raw, apply })) {
          e.preventDefault();
          e.stopPropagation();
        }
      }
      if (e.data === ' ') {
        const kind = blocks.get(before);
        if (
          !kind ||
          !(
            p.row.dataset.kind === 'paragraph' ||
            (p.row.dataset.kind === 'bullet' && kind === 'checklist')
          )
        )
          return;
        trigger(before, 0, () => {
          p.row.dataset.kind = kind;
          p.checked = before.toLowerCase() === '[x] ';
          p.row.dataset.checked = String(p.checked);
          p.view.dispatch(state.tr.delete(1, end));
        });
        return;
      }
      for (const [marker, kind] of inline) {
        if (!before.endsWith(marker)) continue;
        const close = end - marker.length;
        const start = before.lastIndexOf(marker, close - marker.length - 1);
        if (start < 0 || (start > 0 && !/\s/.test(before[start - 1]))) continue;
        const inner = before.slice(start + marker.length, close);
        if (!inner || inner.trim() !== inner || /[\r\n]/.test(inner) || inner.includes(marker[0]))
          continue;
        if (
          ['date', 'page', 'code'].some((name) =>
            state.doc.rangeHasMark(start + 1, end, state.schema.marks[name]),
          )
        )
          return;
        trigger(marker, start, () => {
          const tr = state.tr.delete(close + 1, end).delete(start + 1, start + 1 + marker.length);
          tr.addMark(start + 1, start + 1 + inner.length, state.schema.marks[kind].create());
          p.view.dispatch(tr.removeStoredMark(state.schema.marks[kind]));
        });
        return;
      }
    },
    true,
  );
}
