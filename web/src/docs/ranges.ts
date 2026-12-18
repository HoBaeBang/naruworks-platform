import type { Paragraph } from './paragraph';

export type Span = { p: Paragraph; start: number; end: number; text: string };
type Point = { p: Paragraph; offset: number };

// 문단별 편집 영역이 독립적이어서 문단을 넘는 선택은 각 편집기의 좌표로 나눠 표시한다.
export function paint(spans: Span[]) {
  if (!CSS.highlights) return;
  if (!spans.length) {
    CSS.highlights.delete('docs-selection');
    return;
  }
  const highlight = new Highlight();
  for (const { p, start, end } of spans) {
    const a = p.view.domAtPos(start + 1, 1),
      b = p.view.domAtPos(end + 1, -1);
    const range = document.createRange();
    range.setStart(a.node, a.offset);
    range.setEnd(b.node, b.offset);
    highlight.add(range);
  }
  CSS.highlights.set('docs-selection', highlight);
}

export function bindRanges(
  editor: HTMLElement,
  ordered: () => Paragraph[],
  locked: () => boolean,
  select: (spans: Span[], backward: boolean) => void,
  dragging: (active: boolean) => void,
  signal: AbortSignal,
) {
  let anchor: Point | undefined;
  let crossing = false;
  function point(e: PointerEvent) {
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest('.ProseMirror');
    if (!el || !editor.contains(el)) return;
    const p = ordered().find((p) => p.view.dom === el);
    if (!p || p.leaf || !p.id || p.row.hidden || p.composing || !p.view.editable) return;
    const pos = p.view.posAtCoords({ left: e.clientX, top: e.clientY });
    if (pos) return { p, offset: Math.max(0, Math.min(p.text.length, pos.pos - 1)) };
  }
  function spans(a: Point, b: Point) {
    const list = ordered();
    const i = list.indexOf(a.p),
      j = list.indexOf(b.p);
    if (i < 0 || j < 0 || i === j || locked()) return [];
    const [first, last] = i < j ? [a, b] : [b, a];
    const result: Span[] = [];
    for (const p of list.slice(Math.min(i, j), Math.max(i, j) + 1)) {
      if (p.leaf || p.row.hidden || !p.text) continue;
      const start = p === first.p ? first.offset : 0;
      const end = p === last.p ? last.offset : p.text.length;
      if (end > start) result.push({ p, start, end, text: p.text });
    }
    return result;
  }
  function finish(a: Point, b: Point) {
    const selected = spans(a, b);
    if (!selected.length) return;
    const list = ordered();
    select(selected, list.indexOf(a.p) > list.indexOf(b.p));
  }
  function reset() {
    if (anchor) dragging(false);
    anchor = undefined;
    if (crossing) paint([]);
    crossing = false;
  }
  editor.addEventListener(
    'pointerdown',
    (e) => {
      reset();
      if (
        locked() ||
        e.pointerType === 'touch' ||
        e.button !== 0 ||
        !e.isPrimary ||
        e.ctrlKey ||
        e.metaKey
      )
        return;
      const start = point(e);
      if (!start) return;
      if (e.shiftKey) {
        const p = ordered().find((p) => p.view.hasFocus());
        if (p && p !== start.p && !p.leaf) {
          e.preventDefault();
          finish({ p, offset: p.view.state.selection.anchor - 1 }, start);
          return;
        }
      }
      anchor = start;
      dragging(true);
    },
    { capture: true, signal },
  );
  document.addEventListener(
    'pointermove',
    (e) => {
      if (!anchor || !(e.buttons & 1)) return;
      const end = point(e);
      if (!end) return;
      if (end.p === anchor.p && !crossing) return;
      crossing = end.p !== anchor.p;
      paint(spans(anchor, end));
    },
    { signal },
  );
  document.addEventListener(
    'pointerup',
    (e) => {
      if (!anchor) return;
      const end = point(e);
      const start = anchor;
      reset();
      if (end) finish(start, end);
    },
    { signal },
  );
  document.addEventListener('pointercancel', reset, { signal });
  window.addEventListener('blur', reset, { signal });
  signal.addEventListener('abort', reset, { once: true });
  return reset;
}
