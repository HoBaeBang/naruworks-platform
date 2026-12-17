import { useEffect, useState } from 'react';
import type { FindControls } from './editor';
import { toRange } from './findMatches';

export type TextAnchor = {
  blockId: string;
  baseSeq: number;
  start: number;
  end: number;
  quote: string;
};

export type ThreadView = {
  view?: FindControls;
  seq?: number;
  selectable?: boolean;
};

function readSelection(view: FindControls, baseSeq: number): TextAnchor | undefined {
  const selection = window.getSelection();
  if (!selection || selection.rangeCount !== 1 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const p = view.rows.find(
    (row) => !row.leaf && !row.row.hidden && row.view.dom.contains(range.commonAncestorContainer),
  );
  if (!p || p.dirty || p.composing) return;
  const start = p.view.posAtDOM(range.startContainer, range.startOffset, 1) - 1;
  const end = p.view.posAtDOM(range.endContainer, range.endOffset, -1) - 1;
  const quote = p.text.slice(start, end);
  if (start < 0 || end > p.text.length || !quote.trim() || quote !== range.toString()) return;
  return { blockId: p.id, baseSeq, start, end, quote };
}

export function matchAnchor({ view, seq }: ThreadView, anchor: TextAnchor) {
  if (seq !== anchor.baseSeq) return;
  const p = view?.rows.find((row) => row.id === anchor.blockId);
  if (
    p &&
    p.row.isConnected &&
    !p.leaf &&
    !p.dirty &&
    !p.composing &&
    p.text.slice(anchor.start, anchor.end) === anchor.quote
  )
    return p;
}

export function useThreadTarget({ view, seq, selectable }: ThreadView) {
  const [selected, select] = useState<TextAnchor>();
  const [panel, setPanel] = useState<{ draft?: TextAnchor }>();
  const [target, highlight] = useState<TextAnchor>();

  useEffect(() => {
    if (!view || seq === undefined || !selectable || panel) return;
    const change = () => select(readSelection(view, seq));
    function shortcut(event: KeyboardEvent) {
      if (
        !event.altKey ||
        !(event.ctrlKey || event.metaKey) ||
        event.code !== 'KeyM' ||
        event.isComposing ||
        event.defaultPrevented ||
        !view ||
        seq === undefined
      )
        return;
      if (document.querySelector('dialog[open]')) return;
      const draft = readSelection(view, seq);
      if (draft) {
        event.preventDefault();
        select(undefined);
        setPanel({ draft });
      }
    }
    document.addEventListener('selectionchange', change);
    document.addEventListener('keydown', shortcut);
    return () => {
      document.removeEventListener('selectionchange', change);
      document.removeEventListener('keydown', shortcut);
    };
  }, [view, seq, selectable, panel]);

  useEffect(() => {
    if (!view || !target) return;
    const p = matchAnchor({ view, seq }, target);
    if (!p) return;
    view.reveal(p);
    const range = toRange({ p, ...target });
    if (!range || range.toString() !== target.quote) return;
    if (CSS.highlights) CSS.highlights.set('docs-thread', new Highlight(range));
    else {
      window.getSelection()?.removeAllRanges();
      window.getSelection()?.addRange(range);
    }
    const rect = range.getBoundingClientRect();
    window.scrollBy(0, rect.top - window.innerHeight / 2);
    const reset = () => highlight(undefined);
    document.addEventListener('pointerdown', reset);
    document.addEventListener('keydown', reset);
    return () => {
      CSS.highlights?.delete('docs-thread');
      document.removeEventListener('pointerdown', reset);
      document.removeEventListener('keydown', reset);
    };
  }, [view, seq, target]);

  const draft =
    selectable && selected && matchAnchor({ view, seq }, selected) ? selected : undefined;
  return {
    draft,
    panel,
    show: () => {
      setPanel({ draft });
      select(undefined);
    },
    clear: () => setPanel((current) => current === panel && current ? {} : current),
    close: () => setPanel(undefined),
    jump: (anchor: TextAnchor) => {
      setPanel(undefined);
      highlight(anchor);
    },
  };
}
