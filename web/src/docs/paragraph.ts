import { Schema, type MarkSpec } from 'prosemirror-model';
import { EditorState, TextSelection } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';

export type SourceKind = 'code' | 'math' | 'mermaid';
export function isSource(kind?: string): kind is SourceKind {
  return kind === 'code' || kind === 'math' || kind === 'mermaid';
}
export const isLayout = (kind?: string) =>
  kind === 'columns' || kind === 'tabs' || kind === 'column' || kind === 'tab';
export function isEmptyBlock(kind?: string) {
  return isLayout(kind) || kind === 'divider' || kind === 'toc';
}
export type LocalEdit = { before: string; apply: () => void };
export type InlineMark = { kind: string; start: number; end: number; value: string | null };
export function linkAddress(raw: string) {
  // eslint-disable-next-line no-control-regex -- URL 파싱 전에 ASCII 제어 문자를 거부한다.
  if (raw.length > 2048 || /[\x00-\x1f\x7f]/.test(raw)) return;
  try {
    const url = new URL(raw);
    if (
      ['https:', 'http:'].includes(url.protocol) &&
      !url.username &&
      !url.password &&
      url.href.length <= 2048
    )
      return url.href;
  } catch {
    return;
  }
}

const tint = (kind: string): MarkSpec => ({
  attrs: { value: {} },
  inclusive: false,
  toDOM: (mark) => ['span', { ['data-' + kind]: mark.attrs.value }, 0],
  parseDOM: [
    {
      tag: 'span[data-' + kind + ']',
      getAttrs: (el: HTMLElement) => ({ value: el.getAttribute('data-' + kind) }),
    },
  ],
});
const schema = new Schema({
  marks: {
    date: {
      attrs: { value: {} },
      inclusive: false,
      toDOM: (m) => ['time', { datetime: m.attrs.value, 'data-date': m.attrs.value }, 0],
      parseDOM: [{ tag: 'time[data-date]', getAttrs: (el) => ({ value: el.dataset.date }) }],
    },
    page: {
      attrs: { value: {} },
      inclusive: false,
      toDOM: (m) => [
        'a',
        {
          'data-page': m.attrs.value,
          href: '/docs/' + encodeURIComponent(m.attrs.value),
          target: '_blank',
          rel: 'noopener noreferrer',
        },
        0,
      ],
      parseDOM: [{ tag: 'a[data-page]', getAttrs: (el) => ({ value: el.dataset.page }) }],
    },
    link: {
      attrs: { value: {} },
      inclusive: false,
      toDOM: (m) => [
        'a',
        { href: linkAddress(m.attrs.value) ?? null, target: '_blank', rel: 'noopener noreferrer' },
        0,
      ],
      parseDOM: [
        {
          tag: 'a[href]:not([data-page])',
          getAttrs: (el: HTMLElement) => {
            const value = linkAddress(el.getAttribute('href')!);
            return value ? { value } : false;
          },
        },
      ],
    },
    bold: { inclusive: false, toDOM: () => ['strong', 0], parseDOM: [{ tag: 'strong' }] },
    italic: { inclusive: false, toDOM: () => ['em', 0], parseDOM: [{ tag: 'em' }] },
    underline: { inclusive: false, toDOM: () => ['u', 0], parseDOM: [{ tag: 'u' }] },
    strike: { inclusive: false, toDOM: () => ['s', 0], parseDOM: [{ tag: 's' }] },
    code: { inclusive: false, toDOM: () => ['code', 0], parseDOM: [{ tag: 'code' }] },
    color: tint('color'),
    highlight: tint('highlight'),
  },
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
  synced?: import('./synced').Synced & { title: string; href: string; detachable: boolean };
  syncDraft?: { original: string; value: string; source: string };
  parentId: string | null = null;
  depth = 0;
  checked = false;
  language?: string;
  media?: import('./media').Media;
  image?: import('./images').ImageDescription;
  preview?: AbortController;
  attachment?: import('./attachments').Attachment;
  cells?: string[][];
  get leaf() {
    return (
      this.row.dataset.kind === 'synced' ||
      isSource(this.row.dataset.kind) ||
      this.row.dataset.kind === 'bookmark' ||
      this.row.dataset.kind === 'attachment' ||
      isEmptyBlock(this.row.dataset.kind) ||
      this.row.dataset.kind === 'table'
    );
  }
  nest(parentId: string | null, depth: number) {
    this.parentId = parentId;
    this.depth = depth;
    this.row.dataset.depth = String(depth);
    this.row.style.setProperty('--block-depth', String(depth));
  }
  readonly view: EditorView;
  readonly row = document.createElement('div');
  focus(offset: number) {
    if (this.leaf) {
      this.row
        .querySelector<HTMLElement>(
          '.doc-synced,.layout-bar button[aria-selected=true],.layout-bar button:enabled,.doc-toc,.doc-divider,.doc-table,.doc-source,.doc-attachment,.doc-pdf button,.media-play,.doc-bookmark a,.image-tools button',
        )
        ?.focus();
      return;
    }
    this.select(offset, offset);
  }
  select(start: number, end: number) {
    const view = this.view;
    view.dispatch(
      view.state.tr
        .setSelection(TextSelection.create(view.state.doc, start + 1, end + 1))
        .scrollIntoView(),
    );
    view.focus();
  }
  destroy() {
    this.preview?.abort();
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
    onSelection: () => void,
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
      dispatchTransaction: (tr) => {
        this.view.updateState(this.view.state.apply(tr));
        if (tr.docChanged && !tr.getMeta('remote')) notify();
        if (tr.selectionSet || tr.docChanged) onSelection();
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
  marks: InlineMark[] = [];
  applyMarks(marks: InlineMark[]) {
    if (!marks.length && !this.marks.length) return;
    this.marks = marks;
    const { state } = this.view;
    const tr = state.tr.removeMark(1, this.text.length + 1);
    for (const m of marks) {
      const type = schema.marks[m.kind];
      if (type && m.start >= 0 && m.end <= this.text.length && m.start < m.end)
        tr.addMark(m.start + 1, m.end + 1, type.create({ value: m.value }));
    }
    if (!tr.doc.eq(state.doc)) this.view.dispatch(tr.setMeta('remote', true));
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
