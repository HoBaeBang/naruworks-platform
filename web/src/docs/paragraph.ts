import { Schema } from 'prosemirror-model';
import { EditorState, TextSelection } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';

const schema = new Schema({
  nodes: {
    doc: { content: 'paragraph' },
    paragraph: {
      whitespace: 'pre',
      content: 'text*',
      parseDOM: [{ tag: 'p' }],
      toDOM: () => ['p', 0],
    },
    text: {},
  },
});

// 공통 접두·접미사를 코드 포인트 단위로 찾아 이모지의 서로게이트 쌍을 보존한다.
export function difference(before: string, after: string) {
  const a = Array.from(before),
    b = Array.from(after);
  let left = 0,
    right = 0;
  while (left < a.length && a[left] === b[left]) left++;
  while (
    right < Math.min(a.length, b.length) - left &&
    a[a.length - right - 1] === b[b.length - right - 1]
  )
    right++;
  const start = a.slice(0, left).join('').length;
  const end = before.length - a.slice(a.length - right).join('').length;
  return { range: { start, end }, text: b.slice(left, b.length - right).join('') };
}

export class Paragraph {
  parentId: string | null = null;
  depth = 0;
  checked = false;
  nest(parentId: string | null, depth: number) {
    this.parentId = parentId;
    this.depth = depth;
    this.row.dataset.depth = String(depth);
    this.row.style.setProperty('--block-depth', String(depth));
  }
  readonly view: EditorView;
  readonly row = document.createElement('div');
  focus(offset: number) {
    if (this.row.dataset.kind === 'divider') {
      this.row.querySelector<HTMLElement>('.doc-divider')?.focus();
      return;
    }
    const view = this.view;
    view.dispatch(
      view.state.tr.setSelection(TextSelection.create(view.state.doc, offset + 1)).scrollIntoView(),
    );
    view.focus();
  }
  destroy() {
    this.view.destroy();
    this.row.remove();
  }
  private ime = false;
  constructor(
    parent: HTMLElement,
    public id: string,
    public base: string,
    public seq: number,
    editable: boolean,
    notify: () => void,
  ) {
    const doc = schema.node('doc', null, [
      schema.node('paragraph', null, base ? [schema.text(base)] : []),
    ]);
    this.row.className = 'doc-block';
    parent.append(this.row);
    this.view = new EditorView(this.row, {
      state: EditorState.create({ schema, doc }),
      attributes: {
        role: 'textbox',
        'aria-label':
          (document.documentElement.lang === 'en' ? 'Paragraph ' : '문단 ') +
          parent.childElementCount,
      },
      editable: () => editable,
      handleKeyDown(view, event) {
        if (!view.editable || event.key !== 'Enter' || event.isComposing || view.composing)
          return false;
        view.dispatch(view.state.tr.insertText('\n').scrollIntoView());
        return true;
      },
      handlePaste(view, event) {
        if (!view.editable) return false;
        const text = event.clipboardData?.getData('text/plain');
        if (text)
          view.dispatch(view.state.tr.insertText(text.replace(/\r\n?/g, '\n')).scrollIntoView());
        return true;
      },
      dispatchTransaction: (tr) => {
        this.view.updateState(this.view.state.apply(tr));
        if (tr.docChanged && !tr.getMeta('remote')) notify();
      },
    });
    this.view.dom.addEventListener('compositionstart', () => {
      this.ime = true;
    });
    this.view.dom.addEventListener('compositionend', () => {
      this.ime = false;
      notify();
    });
  }
  get composing() {
    return this.ime || this.view.composing;
  }
  get text() {
    return this.view.state.doc.textContent;
  }
  get dirty() {
    return this.text !== this.base;
  }
  replace(next: string, seq: number) {
    if (this.text !== next) {
      const { range, text } = difference(this.text, next);
      const tr = this.view.state.tr.insertText(text, range.start + 1, range.end + 1);
      this.view.dispatch(tr.setMeta('remote', true));
    }
    this.base = next;
    this.seq = seq;
  }
}
