import { DOMSerializer } from 'prosemirror-model';
import type { Span } from './ranges';
import { linkAddress, type InlineMark } from './paragraph';

type Styles = Map<string, string | null>;
export type Clip = { text: string; marks: InlineMark[] };
const lines = /^(P|DIV|BLOCKQUOTE|H[1-6]|LI|PRE|TR|SECTION|ARTICLE|ADDRESS|HEADER|FOOTER)$/;
const ignored =
  /^(SCRIPT|STYLE|NOSCRIPT|IFRAME|OBJECT|EMBED|TEMPLATE|HEAD|TITLE|INPUT|TEXTAREA|SELECT|BUTTON|AUDIO|VIDEO)$/;
const plain = (s: string): Clip => ({ text: s.replace(/\r\n?/g, '\n'), marks: [] });

function palette(color: string) {
  const key = color.replace(/\s/g, '').toLowerCase();
  if (['blue', 'red', 'green', 'amber'].includes(key)) return key;
  if (key === 'yellow' || key === 'orange') return 'amber';
  const rgb = key.match(/^rgb\((\d+),(\d+),(\d+)\)$/);
  if (!rgb) return;
  const [r, g, b] = rgb.slice(1).map(Number);
  if (Math.max(r, g, b) - Math.min(r, g, b) < 45) return;
  if (b > r && b > g) return 'blue';
  if (g > r && g > b) return 'green';
  if (r >= g && g > b + 35) return 'amber';
  if (r > g && r > b) return 'red';
}

// 외부 CSS나 속성을 복사하지 않고 편집기에서 표현할 수 있는 속성만 고른다.
function styles(el: HTMLElement, parent: Styles) {
  const next = new Map(parent),
    tag = el.tagName,
    css = el.style;
  const weight = css.fontWeight;
  if (weight === 'normal' || (weight && Number(weight) < 600)) next.delete('bold');
  else if (
    tag === 'B' ||
    tag === 'STRONG' ||
    /^H[1-6]$/.test(tag) ||
    weight === 'bold' ||
    Number(weight) >= 600
  )
    next.set('bold', null);
  if (css.fontStyle === 'normal') next.delete('italic');
  else if (tag === 'I' || tag === 'EM' || css.fontStyle === 'italic') next.set('italic', null);
  const decoration = css.textDecorationLine;
  if (tag === 'U' || decoration.includes('underline')) next.set('underline', null);
  if (['S', 'DEL', 'STRIKE'].includes(tag) || decoration.includes('line-through'))
    next.set('strike', null);
  if (tag === 'CODE' || tag === 'PRE') next.set('code', null);
  if (tag === 'A') {
    const url = linkAddress(el.getAttribute('href') ?? '');
    if (url && !el.hasAttribute('data-page')) next.set('link', url);
    else next.delete('link');
  }
  const ink = palette(el.dataset.color ?? (css.color || el.getAttribute('color') || ''));
  const bg = palette(el.dataset.highlight ?? css.backgroundColor);
  if (ink) next.set('color', ink);
  if (bg || tag === 'MARK') next.set('highlight', bg ?? 'amber');
  return next;
}

function rich(html: string): Clip | undefined {
  // template 안의 노드를 실제 문서에 삽입하지 않는다. 이미지도 대체 문구만 읽는다.
  const source = document.createElement('template');
  source.innerHTML = html;
  let text = '',
    breakBefore = false;
  const marks: InlineMark[] = [];
  const last = new Map<string, InlineMark>();
  let overflow = false;
  function append(value: string, active: Styles) {
    if (!value || overflow) return;
    value = value.replace(/\r\n?/g, '\n');
    if (breakBefore && text && !text.endsWith('\n')) text += '\n';
    breakBefore = false;
    const start = text.length;
    text += value;
    for (const [kind, value] of active) {
      const prev = last.get(kind);
      if (prev && prev.end === start && prev.value === value) prev.end = text.length;
      else {
        const mark = { start, end: text.length, kind, value };
        last.set(kind, mark);
        marks.push(mark);
      }
    }
    if (text.length > 65536 || marks.length > 512) overflow = true;
  }
  function visit(node: Node, active: Styles, depth: number, pre: boolean) {
    if (depth > 64) {
      overflow = true;
      return;
    }
    if (node.nodeType === Node.TEXT_NODE) {
      let value = node.textContent ?? '';
      if (!pre) {
        value = value.replace(/[ \t\r\n]+/g, ' ');
        if (!text || breakBefore || /[ \n]$/.test(text)) value = value.replace(/^ /, '');
      }
      append(value, active);
      return;
    }
    if (
      !(node instanceof HTMLElement) ||
      node instanceof HTMLFormElement ||
      ignored.test(node.tagName) ||
      node.hidden ||
      node.style.display === 'none' ||
      node.style.visibility === 'hidden'
    )
      return;
    const tag = node.tagName;
    if (tag === 'BR') {
      append('\n', new Map());
      return;
    }
    if (tag === 'IMG') {
      append(node.getAttribute('alt') ?? '', active);
      return;
    }
    const block = lines.test(tag);
    if (block) breakBefore = true;
    if ((tag === 'TD' || tag === 'TH') && node.previousElementSibling) append('\t', new Map());
    const next = styles(node, active);
    const literal =
      pre ||
      tag === 'PRE' ||
      node.style.whiteSpace.startsWith('pre') ||
      node.hasAttribute('data-pm-slice');
    for (const child of node.childNodes) {
      if (overflow) return;
      visit(child, next, depth + 1, literal);
    }
    if (block) breakBefore = true;
  }
  for (const node of source.content.childNodes) {
    if (overflow) break;
    visit(node, new Map(), 0, false);
  }
  if (text && !overflow) return { text, marks };
}

export function readClipboard(data: DataTransfer, plainOnly: boolean): Clip {
  const html = plainOnly ? '' : data.getData('text/html');
  const fallback = plain(data.getData('text/plain'));
  if (!html || html.length > 2_000_000) return fallback;
  const clip = rich(html);
  return clip ?? fallback;
}

// 문단을 가로지르는 선택에도 기본 편집기의 한 문단 복사처럼 HTML과 평문을 함께 제공한다.
export function copySpans(data: DataTransfer, spans: Span[]) {
  const root = document.createElement('div');
  for (const { p, start, end } of spans) {
    const { doc, schema } = p.view.state;
    const line = document.createElement('p');
    line.style.whiteSpace = 'pre-wrap';
    line.append(
      DOMSerializer.fromSchema(schema).serializeFragment(doc.slice(start + 1, end + 1).content),
    );
    for (const el of line.querySelectorAll('[data-page],[data-date]'))
      el.replaceWith(...el.childNodes);
    root.append(line);
  }
  data.setData('text/plain', spans.map((s) => s.text.slice(s.start, s.end)).join('\n'));
  data.setData('text/html', root.innerHTML);
}
