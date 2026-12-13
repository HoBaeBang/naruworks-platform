import { attachmentView, type Attachment } from './attachments';
import { button, label } from './selection';

export function pdfView(file: Attachment, path: string, signal: AbortSignal) {
  const figure = document.createElement('figure');
  figure.className = 'doc-pdf';
  const tools = document.createElement('figcaption');
  const badge = document.createElement('strong');
  badge.textContent = 'PDF';
  const name = document.createElement('bdi');
  name.textContent = file.name;
  const download = attachmentView(file, path, signal, true);
  tools.append(badge, name, download);

  const sheet = document.createElement('div');
  sheet.className = 'pdf-sheet';
  const controls = document.createElement('div');
  controls.className = 'pdf-controls';
  const prev = button(label('‹ 이전', '‹ Prev'), label('이전 쪽', 'Previous page'));
  const next = button(label('다음 ›', 'Next ›'), label('다음 쪽', 'Next page'));
  const count = document.createElement('span');
  count.setAttribute('aria-live', 'polite');
  const status = document.createElement('p');
  status.setAttribute('role', 'status');
  const retry = button(label('다시 시도', 'Retry'), label('PDF 다시 시도', 'Retry PDF preview'));
  controls.append(prev, count, next);
  figure.append(tools, sheet, controls, status, retry);
  retry.hidden = controls.hidden = true;
  const url = '/api/v1' + path + '/attachments/' + encodeURIComponent(file.id) + '/preview/pdf';
  let current = 0;
  let pages = 0;
  prev.onclick = () => load(current - 1);
  next.onclick = () => load(current + 1);

  async function load(page: number) {
    const focused = document.activeElement;
    const navigating = focused === prev || focused === next || focused === retry;
    prev.disabled = next.disabled = retry.hidden = true;
    status.textContent = label(`${page}쪽을 불러오는 중…`, `Loading page ${page}…`);
    try {
      const response = await fetch(url + '?page=' + page, { signal, cache: 'no-store' });
      if (signal.aborted) return;
      if ([401, 403, 404].includes(response.status)) {
        sheet.replaceChildren();
        controls.hidden = download.hidden = true;
        status.textContent = label(
          'PDF를 열 수 없습니다. 파일 또는 접근 권한을 확인해 주세요.',
          'Cannot open this PDF. Check the file or your access.',
        );
        return;
      }
      const total = Number(response.headers.get('x-page-count'));
      if (
        !response.ok ||
        response.headers.get('content-type') !== 'image/png' ||
        !Number.isSafeInteger(total) ||
        total < page
      )
        throw new Error();
      const image = new Image();
      image.draggable = false;
      image.alt = file.name + label(` · ${page}쪽`, ` · Page ${page}`);
      image.src = URL.createObjectURL(await response.blob());
      try {
        await image.decode();
      } finally {
        URL.revokeObjectURL(image.src);
      }
      if (signal.aborted) return;
      sheet.replaceChildren(image);
      current = page;
      pages = total;
      controls.hidden = false;
      count.textContent = label(`${page} / ${pages}쪽`, `${page} / ${pages}`);
      status.textContent = '';
    } catch {
      if (signal.aborted) return;
      status.textContent = label(
        `PDF ${page}쪽을 표시할 수 없습니다.`,
        `Cannot display PDF page ${page}.`,
      );
      retry.hidden = false;
      retry.onclick = () => load(page);
    } finally {
      prev.disabled = current <= 1;
      next.disabled = current >= pages;
      if (navigating && !signal.aborted && document.activeElement === document.body) {
        const target = !retry.hidden ? retry : focused === prev && !prev.disabled ? prev : next;
        (target.disabled ? prev : target).focus({ preventScroll: true });
      }
    }
  }

  // 접힌 블록과 화면에서 먼 첨부는 보일 때까지 변환을 미룬다.
  const observer = new IntersectionObserver((entries) => {
    if (!entries.some((entry) => entry.isIntersecting) || signal.aborted) return;
    observer.disconnect();
    void load(1);
  });
  observer.observe(figure);
  signal.addEventListener('abort', () => observer.disconnect(), { once: true });
  return figure;
}
