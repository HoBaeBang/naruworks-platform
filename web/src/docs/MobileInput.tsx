import { useLayoutEffect, useReducer, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ListChecks, Plus, Type, Undo2 } from 'lucide-react';
import type { MobileCommand, PageControls } from './editor';

// 현재 선택의 끝만 읽는다. 조합 중인 문단이나 역방향 선택은 다시 만들지 않는다.
function revealCaret(field: HTMLElement, bar: HTMLElement, line: number) {
  const selection = window.getSelection();
  if (!selection?.focusNode || !field.contains(selection.focusNode) || !selection.isCollapsed) return;
  const caret = document.createRange();
  caret.setStart(selection.focusNode, selection.focusOffset);
  caret.collapse(true);
  const rect = caret.getBoundingClientRect();
  const top = rect.height ? rect.top : field.getBoundingClientRect().top;
  const bottom = rect.height ? rect.bottom : top + line;
  const start = (window.visualViewport?.offsetTop ?? 0) + 4;
  const end = bar.getBoundingClientRect().top;
  const space = Math.max(0, Math.min(line, end - start - (bottom - top)));
  if (bottom + space > end) window.scrollBy(0, Math.ceil(bottom + space - end));
  else if (top < start) window.scrollBy(0, Math.floor(top - start));
}

export function MobileInput({ input, undo }: { input: PageControls['input']; undo: boolean }) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const ref = useRef<HTMLDivElement>(null);
  const [field, select] = useState<HTMLElement>();
  const [, refresh] = useReducer(n => n + 1, 0);
  const [composing, compose] = useState(false);
  const state = field && input(field);
  const disabled = composing || !state || state.disabled;

  useLayoutEffect(() => {
    const bar = ref.current!;
    const viewport = window.visualViewport;
    const controller = new AbortController();
    const options = { signal: controller.signal };
    let frame = 0;
    let reveal = false;
    let active: HTMLElement | undefined;
    const layout = () => {
      frame = 0;
      const shouldReveal = reveal;
      reveal = false;
      if (!active || !active.isConnected || !bar.offsetHeight) return;
      const bottom = viewport ? Math.max(0, innerHeight - viewport.height - viewport.offsetTop) : 0;
      bar.style.bottom = bottom + 'px';
      bar.style.left = (viewport?.offsetLeft ?? 0) + 'px';
      bar.style.width = (viewport?.width ?? innerWidth) + 'px';
      const line = parseFloat(getComputedStyle(active).lineHeight) || 28;
      // 입력과 탐색 막대의 기본 여백을 맞춰 버튼을 누르는 도중 문서가 움직이지 않게 한다.
      const inset = Math.ceil(bottom + bar.offsetHeight + 2);
      document.documentElement.style.setProperty('--doc-input-inset', inset + 'px');
      if (shouldReveal && active === document.activeElement) revealCaret(active, bar, line);
    };
    const position = () => {
      if (!frame) frame = requestAnimationFrame(layout);
    };
    const follow = () => {
      if (!active) return;
      reveal = true;
      position();
    };
    const focus = () => {
      const element = document.activeElement;
      if (bar.contains(element)) return;
      const control = element instanceof HTMLElement && input(element);
      active = control && element instanceof HTMLElement ? element : undefined;
      select(active);
      compose(Boolean(control && control.composing));
      if (active) follow();
      else document.documentElement.style.removeProperty('--doc-input-inset');
    };
    const blur = () => queueMicrotask(() => { if (!options.signal.aborted) focus(); });
    const composition = (event: CompositionEvent) => {
      if (active !== event.target) return;
      compose(event.type === 'compositionstart');
      follow();
    };
    const keyboard = (event: KeyboardEvent) => {
      if (event.isComposing || !active) return;
      if (event.altKey && event.key === 'F10' && event.target === active && bar.offsetHeight) {
        event.preventDefault();
        bar.querySelector<HTMLButtonElement>('button:enabled')?.focus({ preventScroll: true });
      } else if (event.key === 'Escape' && bar.contains(event.target as Node)) {
        event.preventDefault();
        active.focus({ preventScroll: true });
      }
    };
    document.addEventListener('focusin', focus, options);
    document.addEventListener('focusout', blur, options);
    document.addEventListener('keydown', keyboard, options);
    document.addEventListener('compositionstart', composition, options);
    document.addEventListener('compositionend', composition, options);
    document.addEventListener('input', follow, options);
    document.addEventListener('selectionchange', follow, options);
    window.addEventListener('resize', follow, options);
    viewport?.addEventListener('resize', follow, options);
    // 사용자가 직접 화면을 스크롤할 때는 막대만 옮기고 본문을 되돌리지 않는다.
    viewport?.addEventListener('scroll', position, options);
    const observer = new ResizeObserver(follow);
    observer.observe(bar);
    focus();
    return () => {
      controller.abort();
      observer.disconnect();
      cancelAnimationFrame(frame);
      document.documentElement.style.removeProperty('--doc-input-inset');
    };
  }, [input]);

  const run = (command: MobileCommand) => {
    if (!field || composing || (field !== document.activeElement && !ref.current?.contains(document.activeElement))) return;
    input(field)?.run(command);
    // 이미 저장 중이라 상태 문구가 같아도 구조 명령을 예약한 직후에는 버튼을 잠근다.
    refresh();
  };
  return (
    <div ref={ref} className="doc-input-bar" role="group" hidden={!state}
      aria-label={label('모바일 본문 편집', 'Mobile text editing')}
      aria-keyshortcuts="Alt+F10"
      onPointerDown={e => e.preventDefault()}>
      <button type="button" disabled={disabled} onClick={() => run('add')}>
        <Plus size={20} aria-hidden />{label('블록 추가', 'Add block')}
      </button>
      <button type="button" disabled={disabled} aria-haspopup="menu" onClick={() => run('format')}>
        <Type size={20} aria-hidden />{label('서식', 'Format')}
      </button>
      <button type="button" disabled={disabled} aria-pressed={state?.checklist} onClick={() => run('checklist')}>
        <ListChecks size={20} aria-hidden />{label('체크리스트', 'Checklist')}
      </button>
      <button type="button" disabled={disabled || !undo} onClick={() => run('undo')}>
        <Undo2 size={20} aria-hidden />{label('실행 취소', 'Undo')}
      </button>
    </div>
  );
}
