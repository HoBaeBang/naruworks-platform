import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ChevronLeft, ChevronRight, Presentation as Screen, X } from 'lucide-react';
import type { PresentationView } from './editor';
import { contentBlocks } from './content';
import { Paragraph } from './paragraph';
import { label } from './selection';
import './presentation.css';

// 중첩 깊이와 무관하게 문서 순서로 나누고 구분선만 있는 구간은 건너뛴다.
function splitSlides(rows: Paragraph[]) {
  const slides: Paragraph[][] = [];
  let current: Paragraph[] = [];
  for (const row of rows) {
    if (row.row.dataset.kind !== 'divider' || row.row.closest('.layout-panel')) current.push(row);
    else if (current.length) {
      slides.push(current);
      current = [];
    }
  }
  if (current.length || !slides.length) slides.push(current);
  return slides;
}

const noop = () => {};

// 발표에서 편집기의 입력·이력·선택 처리기를 공유하지 않는다.
function Slide({ rows, path }: { rows: Paragraph[]; path: string }) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const controller = new AbortController();
    const blocks = rows.map((source) => {
      const p = new Paragraph(
        host.current!,
        source.id,
        source.row.dataset.kind === 'synced' ? '' : source.text,
        source.seq,
        false,
        noop,
        noop,
      );
      if (source.row.dataset.kind !== 'synced') p.view.updateState(source.view.state);
      p.nest(source.parentId, source.depth);
      p.checked = source.checked;
      p.cells = source.cells;
      p.language = source.language;
      p.attachment = source.attachment;
      p.image = source.image;
      p.marks = source.marks;
      const kind = source.row.dataset.kind!;
      p.row.dataset.kind = kind;
      p.row.dataset.checked = String(p.checked);
      p.view.dom.removeAttribute('aria-label');
      p.view.dom.removeAttribute('role');
      if (kind.startsWith('heading')) {
        p.view.dom.setAttribute('role', 'heading');
        p.view.dom.setAttribute('aria-level', kind.slice(-1));
      }
      return p;
    });
    contentBlocks(
      () => blocks,
      noop,
      () => false,
      noop,
      noop,
      noop,
      noop,
      path,
      controller.signal,
    ).render(false);
    return () => {
      controller.abort();
      for (const p of blocks) p.destroy();
    };
  }, [rows, path]);
  return (
    <div className="doc-body" ref={host}>
      {!rows.length && <p>{label('발표할 내용이 없습니다.', 'No content to present.')}</p>}
    </div>
  );
}

function Stage({ view, title, exit }: { view: PresentationView; title: string; exit: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  const touch = useRef<{ x: number; y: number } | null>(null);
  const slides = useMemo(() => splitSlides(view.rows), [view.rows]);
  const [cursor, setCursor] = useState({ id: slides[0][0]?.id, index: 0 });
  // 앞쪽에 슬라이드가 추가돼도 같은 블록을 보여 준다. 삭제된 경우 가까운 번호로 이동한다.
  const found = slides.findIndex((slide) => slide.some((p) => p.id === cursor.id));
  const index = found >= 0 ? found : Math.min(cursor.index, slides.length - 1);
  const slide = slides[index];
  const anchor = slide[0]?.id;
  useLayoutEffect(() => {
    if (cursor.index !== index || cursor.id !== anchor) setCursor({ id: anchor, index });
  }, [index, anchor, cursor]);
  useLayoutEffect(() => {
    const el = dialog.current!;
    const { scrollX, scrollY } = window;
    el.showModal();
    return () => {
      el.close();
      window.scrollTo(scrollX, scrollY);
    };
  }, []);
  useLayoutEffect(() => {
    paper.current!.scrollTop = 0;
    paper.current!.focus({ preventScroll: true });
  }, [anchor]);

  function move(delta: number) {
    const next = index + delta;
    if (slides[next]) setCursor({ id: slides[next][0]?.id, index: next });
  }
  const count = label(
    `슬라이드 ${index + 1} / ${slides.length}`,
    `Slide ${index + 1} of ${slides.length}`,
  );
  return createPortal(
    <dialog
      className="doc-stage"
      aria-label={label('발표 모드', 'Presentation mode')}
      ref={dialog}
      onCancel={(event) => {
        event.preventDefault();
        exit();
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          exit();
        } else if (event.ctrlKey || event.metaKey || event.altKey) {
          if (['z', 'y', 'b', 'i', 'u', 'k'].includes(event.key.toLowerCase()))
            event.preventDefault();
        } else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
          event.preventDefault();
          move(event.key === 'ArrowLeft' ? -1 : 1);
        }
        event.stopPropagation();
      }}
    >
      <div className="stage-tools">
        <strong>{title}</strong>
        <button
          type="button"
          disabled={!index}
          aria-label={label('이전 슬라이드', 'Previous slide')}
          onClick={() => move(-1)}
        >
          <ChevronLeft />
        </button>
        <span aria-live="polite" aria-atomic="true">
          {index + 1} / {slides.length}
        </span>
        <button
          type="button"
          disabled={index === slides.length - 1}
          aria-label={label('다음 슬라이드', 'Next slide')}
          onClick={() => move(1)}
        >
          <ChevronRight />
        </button>
        <button
          type="button"
          className="stage-exit"
          aria-label={label('발표 종료', 'Exit presentation')}
          onClick={exit}
        >
          <X size={19} />
          {label('종료', 'Exit')}
        </button>
      </div>
      <div
        className="stage-progress"
        style={{ width: ((index + 1) / slides.length) * 100 + '%' }}
      />
      <div
        role="region"
        className="stage-page"
        tabIndex={0}
        aria-label={count}
        ref={paper}
        onTouchStart={(e) => {
          const point = e.touches[0];
          touch.current =
            e.touches.length === 1 &&
            !(e.target as Element).closest('pre,.doc-table,.doc-source,.doc-pdf,button,a')
              ? { x: point.clientX, y: point.clientY }
              : null;
        }}
        onTouchEnd={(e) => {
          const start = touch.current;
          touch.current = null;
          if (!start || e.touches.length) return;
          const end = e.changedTouches[0];
          const dx = end.clientX - start.x;
          if (Math.abs(dx) >= 60 && Math.abs(dx) > Math.abs(end.clientY - start.y) * 2)
            move(dx > 0 ? -1 : 1);
        }}
      >
        <Slide rows={slide} path={view.path} />
      </div>
    </dialog>,
    document.body,
  );
}

export function Presentation({
  view,
  title,
  ready,
  synced,
}: {
  view: PresentationView;
  title: string;
  ready: boolean;
  synced: boolean;
}) {
  const [active, setActive] = useState(false);
  const start = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (!ready) setActive(false);
  }, [ready]);
  // 변경을 읽는 동안 새 발표만 막는다. 열려 있는 발표는 다음 본문을 받아 갱신한다.
  const name = label('발표 시작', 'Start presentation');
  return (
    <>
      <button
        type="button"
        className="stage-start"
        aria-label={name}
        title={
          !ready
            ? label('저장 및 연결 후 발표할 수 있습니다.', 'Save and reconnect before presenting.')
            : !synced
              ? label('최신 변경 사항을 불러오는 중입니다.', 'Loading the latest changes.')
              : name
        }
        disabled={!ready || !synced}
        ref={start}
        onClick={() => {
          if (!view.canStart()) return;
          start.current?.focus({ preventScroll: true });
          setActive(true);
        }}
      >
        <Screen size={18} aria-hidden />
        <span>{label('발표', 'Present')}</span>
      </button>
      {active && ready && <Stage view={view} title={title} exit={() => setActive(false)} />}
    </>
  );
}
