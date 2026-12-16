import { syncedView } from './synced';
import { layouts } from './layout';
import { tocView, updateToc } from './toc';
import { bookmarkView } from './bookmarks';
import { pdfView } from './pdf';
import { mediaView } from './media';
import { imageView } from './images';
import { attachmentView } from './attachments';
import { tableView } from './table';
import { sourceView, type OpenSource } from './source';
import { isSource, type Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';

// 접힌 상태는 이 편집기를 열어 둔 동안에만 유지한다. 숨은 자식도 동기화는 계속한다.
export function contentBlocks(
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  openTable: (p: Paragraph, row?: number, col?: number) => void,
  openSource: OpenSource,
  openDescription: (p: Paragraph) => void,
  openBookmark: (p: Paragraph) => void,
  path: string,
  signal: AbortSignal,
) {
  const rendered = new WeakMap<Paragraph, string>();
  const folded = new Set<string>();
  const groups = layouts(issue, locked, layout);
  function layout() {
    const list = ordered();
    let hiddenBelow = Infinity;
    const numbers = new Map<string | null, number>();
    for (const p of list) {
      const kind = p.row.dataset.kind;
      if (p.depth <= hiddenBelow) hiddenBelow = Infinity;
      p.row.hidden = p.depth > hiddenBelow || !!p.row.closest('.layout-panel[hidden]');
      if (p.row.hidden && p.media) p.row.querySelector<HTMLMediaElement>('video,audio')?.pause();
      if (kind === 'toggle') {
        const closed = folded.has(p.id);
        if (closed && !p.row.hidden) hiddenBelow = p.depth;
        const toggle = p.row.querySelector<HTMLButtonElement>('.doc-toggle');
        if (toggle) {
          toggle.setAttribute('aria-expanded', String(!closed));
          toggle.title = closed
            ? label('하위 블록 펼치기', 'Expand blocks')
            : label('하위 블록 접기', 'Collapse blocks');
          toggle.setAttribute('aria-label', toggle.title);
        }
      }
      if (kind === 'numbered') {
        const n = (numbers.get(p.parentId) ?? 0) + 1;
        numbers.set(p.parentId, n);
        p.row.dataset.number = String(n);
      } else numbers.delete(p.parentId);
    }
  }
  function reveal(p: Paragraph) {
    const byId = new Map(ordered().map((row) => [row.id, row]));
    let parent = p.parentId;
    while (parent) {
      groups.reveal(parent);
      folded.delete(parent);
      parent = byId.get(parent)?.parentId ?? null;
    }
    layout();
  }
  const outlines = new Set<HTMLElement>();
  function jump(id: string) {
    const list = ordered();
    const p = list.find((row) => row.id === id);
    if (!p || locked() || list.some((row) => row.composing)) return;
    reveal(p);
    if (p.view.editable) p.focus(0);
    else {
      p.view.dom.tabIndex = -1;
      p.view.dom.focus({ preventScroll: true });
    }
    p.row.scrollIntoView({ block: 'center' });
  }
  function refreshToc() {
    if (!outlines.size) return;
    const headings = ordered().filter((p) => /^heading[1-4]$/.test(p.row.dataset.kind ?? ''));
    for (const nav of outlines) updateToc(nav, headings, jump);
  }
  function render(editable: boolean, activate?: string) {
    outlines.clear();
    const list = ordered();
    const toggles = new Set<string>();
    for (const [i, p] of list.entries()) {
      const kind = p.row.dataset.kind;
      p.row.querySelector('.layout-tools')?.remove();
      const old = p.row.querySelector<HTMLElement>('.doc-marker');
      const focused = old && document.activeElement === old;
      if (kind === 'attachment' && p.attachment?.pdf) {
        if (old?.classList.contains('doc-pdf') && rendered.get(p) === p.attachment.id) continue;
        rendered.set(p, p.attachment.id);
      }
      if (kind === 'attachment' && p.media && p.attachment) {
        const key = JSON.stringify([p.attachment.id, p.media.mime, editable]);
        if (old?.classList.contains('doc-media') && rendered.get(p) === key) {
          old.querySelector('figcaption')!.textContent = p.media.description;
          continue;
        }
        rendered.set(p, key);
      }
      p.preview?.abort();
      p.preview = undefined;
      if (kind === 'attachment' && p.image && p.attachment) {
        const key = JSON.stringify([p.attachment.id, editable]);
        if (old?.classList.contains('doc-image') && rendered.get(p) === key) {
          old.querySelector('img')!.alt = p.image.alt;
          old.querySelector('figcaption')!.textContent = p.image.caption;
          continue;
        }
        rendered.set(p, key);
      }
      if (kind === 'bookmark') {
        const key = JSON.stringify([p.text, p.marks[0]?.value, editable]);
        if (old?.classList.contains('doc-bookmark') && rendered.get(p) === key) continue;
        rendered.set(p, key);
      }
      if (isSource(kind)) {
        const key = JSON.stringify([kind, p.text, p.language, editable]);
        if (old?.classList.contains('doc-source') && rendered.get(p) === key) continue;
        rendered.set(p, key);
      }
      if (kind === 'toc' && old?.classList.contains('doc-toc')) {
        outlines.add(old);
        continue;
      }
      old?.remove();
      p.view.dom.hidden = p.leaf;
      let marker: HTMLElement;
      if (kind === 'synced') marker = syncedView(p, editable, issue, locked);
      else if (isSource(kind)) marker = sourceView(p, kind, editable, openSource);
      else if (kind === 'bookmark') marker = bookmarkView(p, editable, openBookmark);
      else if (kind === 'attachment' && p.attachment) {
        const file = p.attachment;
        if (file.pdf || p.media) {
          p.preview = new AbortController();
          const lifetime = AbortSignal.any([signal, p.preview.signal]);
          marker = p.media
            ? mediaView(p, path, lifetime, editable, openDescription)
            : pdfView(file, path, lifetime);
        } else {
          const download = attachmentView(file, path, signal, Boolean(p.image));
          marker = p.image ? imageView(p, path, download, editable, openDescription) : download;
        }
      } else if (kind === 'table' && p.cells) marker = tableView(p, editable, openTable);
      else if (kind === 'checklist') {
        const check = button('', label(`블록 ${i + 1} 완료`, `Complete block ${i + 1}`));
        check.className = 'doc-check';
        check.setAttribute('role', 'checkbox');
        check.setAttribute('aria-checked', String(p.checked));
        check.disabled = !editable;
        check.onclick = () => {
          if (!locked() && p.view.editable) issue(p, { action: 'setChecked', checked: !p.checked });
        };
        marker = check;
      } else if (kind === 'toggle') {
        toggles.add(p.id);
        const toggle = button('', '');
        toggle.className = 'doc-toggle';
        toggle.onclick = () => {
          if (locked() || ordered().some((row) => row.composing)) return;
          if (folded.has(p.id)) folded.delete(p.id);
          else folded.add(p.id);
          layout();
        };
        marker = toggle;
      } else if (kind === 'toc') {
        marker = tocView(editable);
        outlines.add(marker);
      } else if (kind === 'divider') {
        marker = document.createElement('hr');
        marker.className = 'doc-divider';
        marker.setAttribute('aria-label', label('구분선', 'Divider'));
        if (editable) marker.tabIndex = 0;
      } else if (kind === 'callout') {
        marker = document.createElement('span');
        marker.className = 'doc-note';
        marker.textContent = 'i';
        marker.setAttribute('aria-hidden', 'true');
      } else continue;
      marker.classList.add('doc-marker');
      p.row.insertBefore(marker, p.view.dom);
      if (focused) marker.focus({ preventScroll: true });
    }
    groups.render(list, editable, activate);
    for (const id of folded) if (!toggles.has(id)) folded.delete(id);
    layout();
    refreshToc();
  }
  return {
    resetLayout: groups.reset,
    render,
    refreshToc,
    reveal,
    expand: (p: Paragraph) => {
      if (folded.delete(p.id)) layout();
    },
  };
}
