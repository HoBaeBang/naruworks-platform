import type { Mark } from 'prosemirror-model';
import { TextSelection } from 'prosemirror-state';
import type { LocalEdit, Paragraph } from './paragraph';
import { readClipboard, type Clip } from './clipboard';
import { label } from './selection';

export type Paste = Clip & { action: 'paste'; start: number; end: number };

export function bindPaste(
  p: Paragraph,
  issue: (op: Paste, edit: LocalEdit) => boolean | undefined,
) {
  const dom = p.view.dom;
  let plainOnly = false;
  let notice: HTMLDivElement | undefined;
  function clear() {
    notice?.remove();
    notice = undefined;
  }
  function warn(ko: string, en: string) {
    clear();
    notice = document.createElement('div');
    notice.className = 'paste-notice';
    notice.setAttribute('role', 'alert');
    notice.textContent = label(ko, en);
    p.row.append(notice);
  }
  dom.addEventListener(
    'keydown',
    (e) => {
      clear();
      plainOnly = e.shiftKey && (e.ctrlKey || e.metaKey) && e.code === 'KeyV';
    },
    true,
  );
  dom.addEventListener('keyup', () => {
    plainOnly = false;
  });
  dom.addEventListener('blur', () => {
    plainOnly = false;
  });
  dom.addEventListener('input', clear);
  // ProseMirror의 기본 HTML 파싱 전에 가로채서 검증된 평문과 범위만 삽입한다.
  dom.addEventListener(
    'paste',
    (e) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      clear();
      if (!p.view.editable || p.leaf || !e.clipboardData) return;
      if (p.composing)
        return warn(
          '글자 입력을 마친 뒤 다시 붙여넣어 주세요.',
          'Finish composing before pasting.',
        );
      const { state } = p.view;
      // selectionchange가 늦게 도착해도 사용자가 방금 선택한 범위를 교체한다.
      let { from, to } = state.selection;
      const selection = dom.ownerDocument.getSelection();
      if (selection?.rangeCount) {
        const range = selection.getRangeAt(0);
        if (dom.contains(range.commonAncestorContainer)) {
          from = p.view.posAtDOM(range.startContainer, range.startOffset);
          to = p.view.posAtDOM(range.endContainer, range.endOffset);
        }
      }
      if (from < 1 || to > state.doc.content.size - 1 || from > to)
        return warn('한 문단 안에서 다시 선택해 주세요.', 'Select text within one paragraph.');
      const start = from - 1,
        end = to - 1;
      const { text, marks } = readClipboard(e.clipboardData, plainOnly);
      plainOnly = false;
      if (!text || text.includes('\0'))
        return warn('붙여넣을 수 있는 텍스트가 없습니다.', 'No supported text to paste.');
      const before = p.text;
      if (
        text.length > 65536 ||
        new TextEncoder().encode(before.slice(0, start) + text + before.slice(end)).length > 65536
      ) {
        return warn(
          '한 문단에 65,536바이트까지 입력할 수 있습니다. 나누어 붙여넣어 주세요.',
          'Paste in smaller parts. Each paragraph holds up to 65,536 bytes.',
        );
      }
      const tr = state.tr.insertText(text, from, to);
      tr.removeMark(from, from + text.length);
      for (const m of marks) {
        tr.addMark(
          from + m.start,
          from + m.end,
          state.schema.marks[m.kind].create({ value: m.value }),
        );
      }
      let count = 0;
      let previous: readonly Mark[] = [];
      tr.doc.firstChild?.forEach((node) => {
        for (const mark of node.marks) {
          if (!mark.isInSet(previous)) count++;
        }
        previous = node.marks;
      });
      if (count > 512)
        return warn(
          '문단의 서식이 너무 많습니다. 나누어 붙여넣어 주세요.',
          'Too many styles. Paste in smaller parts.',
        );
      tr.setSelection(TextSelection.create(tr.doc, from + text.length));
      const ok = issue(
        { action: 'paste', text, marks, start, end },
        { before, apply: () => p.view.dispatch(tr.setStoredMarks([]).scrollIntoView()) },
      );
      if (!ok)
        warn(
          '저장이 끝난 뒤 다시 붙여넣어 주세요.',
          'Wait for saving to finish, then paste again.',
        );
    },
    true,
  );
}
