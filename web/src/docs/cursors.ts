import type { Snapshot } from './editor';
import { toRange } from './findMatches';
import type { Paragraph } from './paragraph';
import type { Span } from './ranges';
import { label } from './selection';
import './cursors.css';

type Position = { blockId: string; blockSeq: number; start: number; end: number };
type Cursor = { name: string | null; backward: boolean; spans: Position[] };
type Frame = { baseSeq: number; cursors: Cursor[] };

function visible(p: Paragraph) {
  return !!p.id && !p.leaf && !p.row.hidden && p.row.isConnected && !p.dirty &&
    !p.composing && p.view.dom.getClientRects().length > 0;
}

// 문단을 넘는 편집기 선택은 브라우저의 기본 선택 대신 서식 도구에 남는다.
function selection(rows: Map<string, Paragraph>) {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount !== 1) return;
  const range = sel.getRangeAt(0);
  const list = [...rows.values()];
  const first = list.findIndex((p) => p.view.dom.contains(range.startContainer));
  const last = list.findIndex((p) => p.view.dom.contains(range.endContainer));
  if (first < 0 || last < first || last - first >= 8) return;
  const backward = !sel.isCollapsed && sel.focusNode === range.startContainer &&
    sel.focusOffset === range.startOffset;
  // 보기 회원은 브라우저의 기본 선택으로 문단을 넘을 수 있다.
  const spans = [];
  for (let i = first; i <= last; i++) {
    const p = list[i];
    if (!visible(p) || (sel.isCollapsed && !p.view.hasFocus())) return;
    const start = i === first ? p.view.posAtDOM(range.startContainer, range.startOffset, 1) - 1 : 0;
    const end = i === last ? p.view.posAtDOM(range.endContainer, range.endOffset, -1) - 1 : p.text.length;
    if (start < 0 || start > end || end > p.text.length) return;
    if (first === last && p.text.slice(start, end) !== range.toString()) return;
    if (first === last || start !== end) spans.push({ p, start, end });
  }
  return { spans, backward };
}

export function bindCursors(
  editor: HTMLElement,
  rows: Map<string, Paragraph>,
  ready: () => boolean,
  multiple: () => { spans: Span[]; backward: boolean } | undefined,
  signal: AbortSignal,
) {
  const versions = new Map<string, number>();
  let head = -1;
  let socket: WebSocket | undefined;
  let remote: Frame | undefined;
  let timer = 0, expiry = 0, raf = 0;
  let sent = '', last = -Infinity;
  const layer = document.createElement('div');
  layer.className = 'doc-cursors';
  layer.inert = true;
  layer.setAttribute('aria-hidden', 'true');

  function reset() {
    layer.remove();
    layer.replaceChildren();
    for (let i = 0; i < 4; i++) CSS.highlights?.delete('docs-peer-' + i);
  }

  function clear() {
    window.clearTimeout(expiry);
    remote = undefined;
    reset();
  }

  function active() {
    return !signal.aborted && !document.hidden && !editor.hidden && editor.isConnected &&
      !document.body.classList.contains('doc-checking-row') &&
      !document.querySelector('dialog[open]') && ready();
  }

  function draw() {
    raf = 0;
    reset();
    if (!remote || remote.baseSeq !== head || !active()) return;
    const groups = new Map<number, Range[]>();
    const placed: { x: number; y: number }[] = [];
    for (const [index, cursor] of remote.cursors.entries()) {
      const parts: Span[] = [];
      for (const s of cursor.spans) {
        const p = rows.get(s.blockId);
        if (!p || !visible(p) || versions.get(s.blockId) !== s.blockSeq ||
            s.start < 0 || s.end < s.start || s.end > p.text.length) break;
        parts.push({ p, start: s.start, end: s.end, text: p.text });
      }
      if (!parts.length || parts.length !== cursor.spans.length) continue;
      const tone = index % 4;
      const ranges = groups.get(tone) ?? [];
      for (const part of parts) {
        const range = toRange(part);
        if (range && !range.collapsed) ranges.push(range);
      }
      groups.set(tone, ranges);
      const tip = parts[cursor.backward ? 0 : parts.length - 1];
      const box = tip.p.view.coordsAtPos((cursor.backward ? tip.start : tip.end) + 1);
      if (box.top < 0 || box.bottom > innerHeight || box.left < 0 || box.left > innerWidth) continue;
      const hit = document.elementFromPoint(box.left, (box.top + box.bottom) / 2);
      if (!hit || !tip.p.row.contains(hit)) continue;
      const caret = document.createElement('div');
      caret.className = 'doc-peer-caret';
      caret.dataset.tone = String(tone);
      caret.style.left = box.left + 'px';
      caret.style.top = box.top + 'px';
      caret.style.height = box.bottom - box.top + 'px';
      const badge = document.createElement('bdi');
      badge.textContent = cursor.name || label('회원', 'Member');
      const x = Math.max(4, Math.min(box.left, innerWidth - 104));
      let y = box.top - 21;
      while (placed.some((p) => Math.abs(p.x - x) < 104 && Math.abs(p.y - y) < 21)) y -= 21;
      placed.push({ x, y });
      badge.style.left = (x - box.left) + 'px';
      badge.style.top = (y - box.top) + 'px';
      caret.append(badge);
      layer.append(caret);
    }
    if (layer.childElementCount) document.body.append(layer);
    if (CSS.highlights) for (const [tone, ranges] of groups) {
      if (ranges.length) CSS.highlights.set('docs-peer-' + tone, new Highlight(...ranges));
    }
  }
  function render() {
    if (!raf && remote) raf = requestAnimationFrame(draw);
  }

  function publish() {
    window.clearTimeout(timer);
    if (!socket || socket.readyState !== WebSocket.OPEN) return;
    const delay = 250 - (performance.now() - last);
    if (delay > 0) {
      timer = window.setTimeout(publish, delay);
      return;
    }
    // 원문·선택 문자열·로컬 초안을 직렬화하지 않는다.
    const selected = active() && document.hasFocus() ? (multiple() ?? selection(rows)) : undefined;
    const spans: Position[] = [];
    if (selected && selected.spans.length <= 8) {
      for (const { p, start, end } of selected.spans) {
        const blockSeq = versions.get(p.id);
        if (!visible(p) || blockSeq === undefined || rows.get(p.id) !== p) {
          spans.length = 0;
          break;
        }
        spans.push({ blockId: p.id, blockSeq, start, end });
      }
    }
    const packet = (positions: Position[]) => JSON.stringify({
      type: 'cursor', baseSeq: head, spans: positions, backward: selected?.backward ?? false,
    });
    let next = spans.length ? packet(spans) : '';
    if (next.length > 1024) next = '';
    if (next !== sent || (next && performance.now() - last >= 2000)) {
      if (!socket.bufferedAmount) {
        socket.send(next || packet([]));
        last = performance.now();
        sent = next;
      }
    }
    if (next || sent) timer = window.setTimeout(publish, 2000);
  }
  function refresh() {
    if (document.hidden || editor.hidden || document.querySelector('dialog[open]')) clear();
    else render();
    publish();
  }
  function disconnect() {
    socket = undefined;
    sent = '';
    last = -Infinity;
    window.clearTimeout(timer);
    cancelAnimationFrame(raf);
    raf = 0;
    clear();
  }

  for (const name of ['selectionchange', 'visibilitychange', 'focusin', 'focusout',
    'compositionstart', 'compositionend', 'input', 'pointerup']) {
    document.addEventListener(name, refresh, { signal });
  }
  window.addEventListener('blur', refresh, { signal });
  window.addEventListener('focus', refresh, { signal });
  window.addEventListener('scroll', render, { capture: true, passive: true, signal });
  window.addEventListener('resize', render, { signal });
  const size = new ResizeObserver(render);
  size.observe(editor);
  const changes = new MutationObserver(refresh);
  changes.observe(editor, { attributes: true, attributeFilter: ['hidden'], subtree: true });
  signal.addEventListener('abort', () => {
    size.disconnect();
    changes.disconnect();
    disconnect();
  }, { once: true });

  return {
    open(ws: WebSocket) {
      socket = ws;
      publish();
    },
    snapshot(doc: Snapshot) {
      head = doc.headSeq;
      if (remote && remote.baseSeq < head) clear();
      if (doc.fullSnapshot) versions.clear();
      for (const b of doc.blocks) versions.set(b.blockId, b.lastSeq);
      refresh();
    },
    receive(frame: Frame) {
      clear();
      if (!frame.cursors.length || document.hidden || frame.baseSeq < head ||
          editor.hidden || document.querySelector('dialog[open]')) return;
      remote = frame;
      expiry = window.setTimeout(clear, 7500);
      render();
    },
    refresh, clear, disconnect,
  };
}
