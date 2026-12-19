import { useCallback, useEffect, useRef, useState, useMemo, useLayoutEffect } from 'react';
import { createPortal } from 'react-dom';
import { Search, ChevronDown, ChevronUp, X } from 'lucide-react';
import { label } from './selection';
import type { FindControls } from './editor';
import { findMatches, highlight } from './findMatches';

export function Find({
  view,
  slot,
  ready,
}: {
  view: FindControls;
  slot: HTMLElement;
  ready: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [replacement, setReplacement] = useState('');
  const [sources, setSources] = useState(false);
  const [index, setIndex] = useState(0);
  const [message, notify] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const waiting = useRef<{ count: number; advance: number } | null>(null);
  const hits = useMemo(
    () => findMatches(view.rows, open ? query : '', sources),
    [view, open, query, sources],
  );
  const pos = index < hits.length ? index : 0;
  const active = hits[pos];
  const title = view.editable
    ? label('찾기 및 바꾸기', 'Find and replace')
    : label('문서에서 찾기', 'Find in document');

  const show = useCallback(() => {
    const selection = window.getSelection();
    if (
      selection?.anchorNode &&
      slot.parentElement?.querySelector('.doc-body')?.contains(selection.anchorNode)
    ) {
      const text = selection.toString();
      if (text && !text.includes('\n')) {
        setQuery(text);
        setIndex(0);
      }
    }
    notify('');
    setOpen(true);
    input.current?.focus();
    input.current?.select();
  }, [slot]);
  function close() {
    setOpen(false);
    setSources(false);
    const button = toggle.current;
    const target = button?.offsetWidth ? button : button?.closest('.doc-layout')?.querySelector<HTMLButtonElement>('.doc-more');
    target?.focus({ preventScroll: true });
  }
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (
        e.defaultPrevented ||
        e.isComposing ||
        e.keyCode === 229 ||
        e.altKey ||
        document.querySelector('dialog[open]')
      )
        return;
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.shiftKey &&
        (e.code === 'KeyF' || e.key.toLowerCase() === 'f')
      ) {
        e.preventDefault();
        show();
      } else if (open && e.key === 'Escape') {
        e.preventDefault();
        close();
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [open, show]);
  useLayoutEffect(() => {
    if (open) {
      input.current?.focus({ preventScroll: true });
      input.current?.select();
      if (slot.getBoundingClientRect().top >= window.innerHeight)
        slot.scrollIntoView({ block: 'start' });
    }
  }, [open, slot]);
  useLayoutEffect(() => {
    if (!active) return;
    if (active.p.row.hidden) view.reveal(active.p);
    return highlight(hits, active, slot);
  }, [hits, active, slot, view]);
  useEffect(() => {
    const pending = waiting.current;
    if (!pending) {
      notify('');
      return;
    }
    if (!view.result) return;
    waiting.current = null;
    if (view.result === 'done') {
      notify(label(pending.count + '건을 바꿨습니다.', pending.count + ' replaced.'));
      if (pending.advance) setIndex((n) => n + pending.advance);
    } else if (view.result === 'stale') {
      notify(
        label(
          '다른 변경이 먼저 저장됐습니다. 검색 결과를 다시 확인해 주세요.',
          'The document changed. Check the matches again.',
        ),
      );
    } else
      notify(
        label(
          '바꾸지 못했습니다. 문단이나 셀의 길이를 확인해 주세요.',
          'Check the paragraph or cell length.',
        ),
      );
  }, [view]);
  function move(direction: number) {
    if (!hits.length) return;
    notify('');
    setIndex((pos + direction + hits.length) % hits.length);
  }
  const allowed = ready && !!active && query !== replacement;
  function replace(all: boolean) {
    if (!allowed) return;
    const hit = all ? hits[0] : active;
    if (
      !view.replace(hit.p, {
        action: 'replace',
        query,
        replacement,
        all,
        sources,
        ...(all ? {} : { start: hit.start, cell: hit.cell }),
      })
    ) {
      notify(
        label('저장 후 검색 결과를 다시 확인해 주세요.', 'Wait for saving and review the matches.'),
      );
      return;
    }
    waiting.current = {
      count: all ? hits.length : 1,
      advance: all ? 0 : replacement.split(query).length - 1,
    };
    setIndex(all ? 0 : pos);
    notify(label('저장 중', 'Saving'));
  }
  const previous = label('이전 결과', 'Previous match');
  const next = label('다음 결과', 'Next match');
  const cancel = label('찾기 닫기', 'Close find');
  const search = label('찾을 내용', 'Find text');
  const replaceWith = label('바꿀 내용', 'Replace with');
  return (
    <>
      <button
        type="button"
        ref={toggle}
        className="doc-find-toggle"
        aria-label={title}
        aria-expanded={open}
        title={title + ' (Ctrl/⌘ F)'}
        onClick={() => (open ? close() : show())}
      >
        <Search size={17} aria-hidden />
      </button>
      {open &&
        createPortal(
          <div className="doc-find" role="search" aria-label={title}>
            <div className="find-line">
              <div className="find-field">
                <Search size={16} aria-hidden />
                <input
                  ref={input}
                  autoComplete="off"
                  aria-label={search}
                  placeholder={search}
                  value={query}
                  onChange={(e) => {
                    setQuery(e.target.value);
                    setIndex(0);
                    notify('');
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) {
                      e.preventDefault();
                      move(e.shiftKey ? -1 : 1);
                    }
                  }}
                />
                <span aria-live="polite" className="find-count">
                  {query
                    ? active
                      ? pos + 1 + ' / ' + hits.length
                      : label('결과 없음', 'No matches')
                    : ''}
                </span>
              </div>
              <button
                type="button"
                aria-label={previous}
                title={previous}
                disabled={!active}
                onClick={() => move(-1)}
              >
                <ChevronUp size={17} />
              </button>
              <button
                type="button"
                aria-label={next}
                title={next}
                disabled={!active}
                onClick={() => move(1)}
              >
                <ChevronDown size={17} />
              </button>
              <button type="button" aria-label={cancel} title={cancel} onClick={close}>
                <X size={17} />
              </button>
            </div>
            {view.editable && (
              <div className="find-line">
                <div className="find-field">
                  <input
                    autoComplete="off"
                    aria-label={replaceWith}
                    placeholder={label('바꿀 내용 (비우면 삭제)', 'Replace with (blank deletes)')}
                    value={replacement}
                    onChange={(e) => {
                      setReplacement(e.target.value);
                      notify('');
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) {
                        e.preventDefault();
                        replace(false);
                      }
                    }}
                  />
                </div>
                <button
                  type="button"
                  className="find-one"
                  disabled={!allowed}
                  onClick={() => replace(false)}
                >
                  {label('바꾸기', 'Replace')}
                </button>
                <button
                  type="button"
                  className="find-all"
                  disabled={!allowed}
                  onClick={() => replace(true)}
                >
                  {label('모두 바꾸기', 'Replace all')}
                </button>
              </div>
            )}
            <div className="find-info">
              <label>
                <input
                  type="checkbox"
                  checked={sources}
                  onChange={(e) => {
                    setSources(e.target.checked);
                    setIndex(0);
                    notify('');
                  }}
                />
                {label('코드·수식·Mermaid 원문 포함', 'Include code, math and Mermaid')}
              </label>
              <span role="status">
                {message || label('본문과 표 · 대소문자 구분', 'Text and tables · Case sensitive')}
              </span>
            </div>
          </div>,
          slot,
        )}
    </>
  );
}
