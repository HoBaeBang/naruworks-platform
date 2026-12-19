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

// 초점 직후 ProseMirror는 문단 시작으로 이동한 커서를 브라우저의 자동 초기화로
// 보고 되돌릴 수 있다. Home과 ⌘↑의 기본 동작은 그대로 두고 실제로 처음에 도달했을
// 때만 선택을 먼저 동기화한다. 줄바꿈과 플랫폼별 키 동작은 브라우저가 결정한다.
function syncHome(view: EditorView) {
  const doc = view.dom.ownerDocument;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const cancel = () => controller.abort();
  const sync = () => {
    cancel();
    const selection = doc.getSelection();
    if (view.isDestroyed || !view.hasFocus() || !view.editable || view.composing ||
        !selection?.isCollapsed || !selection.focusNode || !view.dom.contains(selection.focusNode) ||
        view.posAtDOM(selection.focusNode, selection.focusOffset) !== 1 || view.state.selection.head === 1)
      return;
    view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, 1)));
  };
  // selectionchange가 keyup보다 먼저 오는 경우와 다음 프레임에 오는 경우를 모두 처리한다.
  doc.addEventListener('selectionchange', sync, options);
  doc.addEventListener('keyup', sync, options);
  doc.addEventListener('keydown', cancel, options);
  doc.addEventListener('blur', cancel, options);
  doc.addEventListener('compositionstart', cancel, options);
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
  private lastEdit?: { before: string; after: string; start: number };

  // 붙어 있는 같은 문구를 지우면 문자열 비교만으로는 앞과 뒤를 구분할 수 없다.
  // 실제 한 번의 입력 위치에서도 같은 길이의 최소 편집으로 재현될 때만 그 위치를 쓴다.
  localDifference(after: string) {
    const edit = difference(this.base, after);
    const last = this.lastEdit;
    if (!last || last.before !== this.base || last.after !== after) return edit;
    const { start } = last;
    const end = start + edit.range.end - edit.range.start;
    const text = after.slice(start, start + edit.text.length);
    if (
      start < 0 ||
      start >= edit.range.start ||
      this.base.slice(0, start) + text + this.base.slice(end) !== after ||
      [this.base[start], this.base[end], after[start], after[start + text.length]].some(
        (c) => c && c.charCodeAt(0) >= 0xdc00 && c.charCodeAt(0) <= 0xdfff,
      )
    )
      return edit;
    return { range: { start, end }, text };
  }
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
      handleKeyDown: (view, event) => {
        const home = event.key === 'Home' && !event.metaKey;
        const commandUp = event.key === 'ArrowUp' && event.metaKey && !event.ctrlKey;
        if ((home || commandUp) && !event.shiftKey && !event.altKey &&
            !event.isComposing && event.keyCode !== 229 && view.editable && !this.composing &&
            view.state.selection.empty)
          syncHome(view);
        if (!view.editable || event.key !== 'Enter' || event.isComposing || view.composing)
          return false;
        view.dispatch(view.state.tr.insertText('\n').scrollIntoView());
        return true;
      },
      dispatchTransaction: (tr) => {
        this.view.updateState(this.view.state.apply(tr));
        if (tr.docChanged) {
          this.lastEdit = undefined;
          if (!tr.getMeta('remote')) {
            if (tr.mapping.maps.length === 1)
              tr.mapping.maps[0].forEach((start) => {
                this.lastEdit = {
                  before: tr.before.textContent,
                  after: this.text,
                  start: start - 1,
                };
              });
            notify();
          }
        }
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
    this.lastEdit = undefined;
    if (this.text !== next) {
      const { range, text } = difference(this.text, next);
      const tr = this.view.state.tr.insertText(text, range.start + 1, range.end + 1);
      this.view.dispatch(tr.setMeta('remote', true));
    }
    this.base = next;
    this.seq = seq;
  }
}
