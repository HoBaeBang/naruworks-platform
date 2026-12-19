import { useLayoutEffect, useRef, type ReactNode } from 'react';

// 표와 같은 수명으로만 위치를 보관한다. 보기나 접근 순번이 바뀌면 이전 셀도 폐기한다.
export function TableViewport({ children }: { children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const position = useRef<ReturnType<typeof trackTable> | null>(null);
  useLayoutEffect(() => {
    const tracker = trackTable(root.current!);
    position.current = tracker;
    return () => {
      tracker.dispose();
      position.current = null;
    };
  }, []);
  useLayoutEffect(() => position.current?.refresh());
  return <div ref={root} className="db-scroll db-table-scroll">{children}</div>;
}

function trackTable(root: HTMLDivElement) {
  const table = root.querySelector('table')!;
  const headers = table.tHead!.rows[0].cells;
  let column: { cell: HTMLTableCellElement; fraction: number } | 'end' | undefined;
  let row: { element: Element; top: number; applied: number } | undefined;
  let focus: HTMLTableCellElement | undefined;
  let width = root.clientWidth;
  let extent = root.scrollWidth;
  let height = window.innerHeight;
  let left = root.scrollLeft;
  let top = window.scrollY;
  const changed = () => width !== root.clientWidth || extent !== root.scrollWidth || height !== window.innerHeight;

  // 브라우저가 폭을 넓히며 자동으로 줄인 scrollLeft는 직접 이동한 기준을 덮지 않는다.
  const rememberColumn = () => {
    if (changed() || left === root.scrollLeft) return;
    left = root.scrollLeft;
    focus = undefined;
    column = undefined;
    if (left <= 0) return;
    if (left >= extent - width - 1) {
      column = 'end';
      return;
    }
    const edge = headers[0].getBoundingClientRect().right;
    for (let i = 1; i < headers.length; i++) {
      const rect = headers[i].getBoundingClientRect();
      if (rect.right > edge) {
        column = { cell: headers[i], fraction: (edge - rect.left) / rect.width };
        break;
      }
    }
  };

  const readRow = () => {
    if (document.querySelector('dialog:modal')) return;
    top = window.scrollY;
    row = undefined;
    const box = root.getBoundingClientRect();
    if (!top || box.top > 0 || box.bottom < 0) return;
    const element = document.elementFromPoint(box.left + 8, 1)?.closest('tr');
    if (element && table.contains(element)) {
      const y = element.getBoundingClientRect().top;
      row = { element, top: y, applied: y };
    }
  };
  const rememberRow = () => {
    if (!changed() && top !== window.scrollY) readRow();
  };

  // Tab과 Shift+Tab으로 이동할 때 제목 뒤에 숨은 셀만 스크롤한다.
  const reveal = (cell: HTMLTableCellElement | undefined) => {
    if (!cell || !cell.contains(document.activeElement) || !cell.offsetWidth) return;
    const box = cell.getBoundingClientRect();
    const start = headers[0].getBoundingClientRect().right;
    const end = root.getBoundingClientRect().right;
    root.scrollLeft += box.left < start ? box.left - start : Math.max(0, box.right - end);
  };
  const onFocus = (event: FocusEvent) => {
    const cell = (event.target as Element).closest<HTMLTableCellElement>('[data-primary]');
    reveal(cell ?? undefined);
    rememberColumn();
    focus = cell ?? undefined;
  };

  const refresh = (resized = false) => {
    if (row && !table.contains(row.element)) row = undefined;
    const layoutChanged = changed();
    // 한 프레임에 펼쳤다 접으면 중간 크기에서 스크롤만 제한되고 resize에는
    // 원래 크기가 온다. 이때도 뒤따르는 scroll이 기준을 바꾸기 전에 복원한다.
    if (!layoutChanged && !resized) {
      // 필터나 정렬이 행 순서를 바꿨을 때 과거 위치로 되돌리지 않는다.
      if (row && Math.abs(row.element.getBoundingClientRect().top - row.applied) > 1) readRow();
      return;
    }
    width = root.clientWidth;
    extent = root.scrollWidth;
    height = window.innerHeight;
    if (extent > width) {
      // 같은 프레임에 스크롤과 크기 변경이 함께 오면 아직 scroll 이벤트가 오지 않을 수 있다.
      if (layoutChanged && root.scrollLeft !== Math.min(left, extent - width)) rememberColumn();
      if (column === 'end') root.scrollLeft = extent - width;
      else if (column && table.contains(column.cell)) {
        const rect = column.cell.getBoundingClientRect();
        root.scrollLeft = rect.left - headers[1].getBoundingClientRect().left + rect.width * column.fraction;
      }
      reveal(focus);
    }
    left = root.scrollLeft;
    if (row && !document.querySelector('dialog:modal')) {
      const rect = row.element.getBoundingClientRect();
      if (rect.height) {
        window.scrollBy(0, Math.round(rect.top - Math.max(row.top, 1 - rect.height)));
        // 문서 끝에 닿아 원하는 위치까지 못 가면 실제 도달한 좌표만 따로 갱신한다.
        row.applied = row.element.getBoundingClientRect().top;
      }
    }
    top = window.scrollY;
  };

  const onResize = () => refresh(true);
  const observer = new ResizeObserver(() => refresh());
  observer.observe(root);
  observer.observe(table);
  root.addEventListener('scroll', rememberColumn, { passive: true });
  root.addEventListener('focusin', onFocus);
  window.addEventListener('scroll', rememberRow, { passive: true });
  window.addEventListener('resize', onResize);
  return {
    refresh,
    dispose() {
      observer.disconnect();
      root.removeEventListener('scroll', rememberColumn);
      root.removeEventListener('focusin', onFocus);
      window.removeEventListener('scroll', rememberRow);
      window.removeEventListener('resize', onResize);
    },
  };
}
