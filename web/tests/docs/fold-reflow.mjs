import { expect } from '@playwright/test';

// 트리가 고정된 상태에서 화면을 접는다. React 갱신 뒤의 배치만 검사하면
// 첫 배치에서 더보기 버튼이 화면 밖에 나갔어도 통과할 수 있다.
export async function watchFold(page, width) {
  const pinned = await page.evaluate(width => {
    const dock = document.querySelector('.tree-dock');
    const workspace = document.querySelector('.doc-workspace');
    const layout = document.querySelector('.doc-layout');
    let first;
    function capture() {
      if (innerWidth !== width) return;
      window.removeEventListener('resize', capture, true);
      const box = layout.getBoundingClientRect();
      first = {
        tree: getComputedStyle(dock).visibility,
        offset: box.left - workspace.getBoundingClientRect().left,
        layout: box.width,
        workspace: workspace.clientWidth,
        more: document.querySelector('.doc-more').getBoundingClientRect().right,
        scroll: document.documentElement.scrollWidth,
      };
    }
    window.addEventListener('resize', capture, true);
    window.readFirstFold = () => {
      // 크기 변경 이벤트보다 검사가 먼저 실행돼도 현재 배치를 바로 읽는다.
      if (!first) capture();
      delete window.readFirstFold;
      return first;
    };
    return dock.dataset.pinned === 'true' && getComputedStyle(dock).visibility === 'visible';
  }, width);
  expect(pinned).toBe(true);
  return async () => {
    const frame = await page.evaluate(() => window.readFirstFold());
    expect(frame.scroll).toBeLessThanOrEqual(width);
    expect(frame.more).toBeLessThanOrEqual(width);
    expect(frame.offset).toBe(0);
    expect(frame.layout).toBe(frame.workspace);
    expect(frame.tree).toBe('hidden');
  };
}
