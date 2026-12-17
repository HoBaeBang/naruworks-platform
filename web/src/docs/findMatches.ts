import { isSource, type Paragraph } from './paragraph';

export type Match = { p: Paragraph; start: number; end: number; cell?: [number, number] };

export function findMatches(rows: Paragraph[], query: string, sources: boolean) {
  const hits: Match[] = [];
  if (!query) return hits;
  for (const p of rows) {
    const scan = (text: string, cell?: [number, number]) => {
      let start = text.indexOf(query);
      while (start !== -1) {
        const end = start + query.length;
        hits.push({ p, start, end, cell });
        start = text.indexOf(query, end);
      }
    };
    if (p.cells) p.cells.forEach((row, r) => row.forEach((value, c) => scan(value, [r, c])));
    else if (!p.leaf || (sources && isSource(p.row.dataset.kind))) scan(p.text);
  }
  return hits;
}

export function toRange({ p, start, end, cell }: Match) {
  if (!p.row.isConnected) return;
  const range = document.createRange();
  if (!p.leaf) {
    if (end > p.text.length) return;
    const a = p.view.domAtPos(start + 1, 1),
      b = p.view.domAtPos(end + 1, -1);
    range.setStart(a.node, a.offset);
    range.setEnd(b.node, b.offset);
  } else {
    // 코드 강조 태그가 글자를 여러 노드로 나누더라도 원문 위치로 찾는다.
    const node = cell
      ? p.row.querySelector('table')?.rows[cell[0]]?.cells[cell[1]]
      : p.row.querySelector('pre');
    if (!node) return;
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    let pos = 0,
      part;
    while ((part = walker.nextNode())) {
      const next = pos + (part.textContent?.length ?? 0);
      if (pos <= start && start < next) range.setStart(part, start - pos);
      if (end <= next) {
        range.setEnd(part, end - pos);
        return range;
      }
      pos = next;
    }
    return;
  }
  return range;
}

// 편집 DOM과 실행 취소 이력에 표시용 태그를 남기지 않는다.
export function highlight(hits: Match[], active: Match, slot: HTMLElement) {
  const p = active.p;
  const details = p.row.querySelector('details');
  if (details) details.open = true;
  const range = toRange(active);
  // 언어별 강조 모듈을 늦게 불러온 경우 코드 본문이 표시되면 현재 결과도 다시 칠한다.
  let observer: MutationObserver | undefined;
  let clear: (() => void) | undefined;
  if (!range && p.row.dataset.kind === 'code') {
    observer = new MutationObserver(() => {
      if (!p.row.querySelector('pre')) return;
      observer?.disconnect();
      p.row.classList.remove('doc-found');
      clear = highlight(hits, active, slot);
    });
    observer.observe(p.row, { childList: true, subtree: true });
  }
  if (CSS.highlights && range) {
    const nearby = new Highlight();
    // 긴 문서도 모든 결과를 탐색하되 동시에 만드는 DOM 범위 수는 제한한다.
    const offset = Math.max(0, hits.indexOf(active) - 150);
    for (const hit of hits.slice(offset, offset + 300)) {
      if (hit === active || hit.p.row.hidden) continue;
      const other = toRange(hit);
      if (other) nearby.add(other);
    }
    CSS.highlights.set('docs-find', nearby);
    CSS.highlights.set('docs-current', new Highlight(range));
  } else p.row.classList.add('doc-found');
  const target = range?.startContainer.parentElement ?? p.row;
  target.closest('td,th,pre')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  const rect = range?.getBoundingClientRect() ?? p.row.getBoundingClientRect();
  const top = slot.offsetHeight + 28;
  if (rect.top < top || rect.bottom > window.innerHeight - 30)
    window.scrollBy(0, rect.top - (window.innerHeight + top) / 2);
  return () => {
    observer?.disconnect();
    clear?.();
    p.row.classList.remove('doc-found');
    CSS.highlights?.delete('docs-current');
    CSS.highlights?.delete('docs-find');
  };
}
