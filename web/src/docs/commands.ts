import { remember,remembered } from './synced';
import { slashSearch } from './slash';
import type { Paste } from './paste';
import type { Markdown } from './markdown';
import type { OpenSource } from './source';
import { isLayout, isEmptyBlock, isSource, type SourceKind, type Paragraph } from './paragraph';
import { blockSelection, button, label, type Batch } from './selection';
export type Replace = {
  action: 'replace';
  query: string;
  replacement: string;
  all: boolean;
  start?: number;
  cell?: [number, number];
  sources: boolean;
};
export type PageState = 'active' | 'locked' | 'archived' | 'trashed';
export type PropertyKind = 'button' | 'verification' | 'text' | 'number' | 'checkbox' | 'select' | 'multiSelect' | 'status'
  | 'date' | 'dateRange' | 'url' | 'email' | 'phone' | 'location' | 'place' | 'assignee' | 'file' | 'relation' | 'formula' | 'rollup' | keyof typeof rowRecords;
export const rowRecords = {
  autoNumber: ['자동 번호', 'Auto number'],
  createdBy: ['생성자', 'Created by'],
  createdAt: ['생성 시각', 'Created time'],
  editedBy: ['수정자', 'Last edited by'],
  editedAt: ['수정 시각', 'Last edited time'],
} as const;
export const stageNames = {
  ko: { todo: '준비', inProgress: '진행', done: '완료' },
  en: { todo: 'To do', inProgress: 'In progress', done: 'Done' },
};
export type Stage = keyof typeof stageNames.ko;
export type OptionDraft = { id?: string; name: string; stage?: Stage };
export type PropertyValue = string | boolean | string[];
export type AccessMode = 'inherit' | 'readOnly' | 'hidden';
export type ButtonDefinition = { fieldId: string; argument: string; paused: boolean };
export type TaskLink = { relatedId: string; kind: 'parent' | 'predecessor'; dateBy?: string };
export type ReactionKind = 'like' | 'heart' | 'celebrate';
export type RuleColor = 'blue' | 'green' | 'amber' | 'red' | 'purple';
export type ViewRule = { color?: RuleColor; propertyId: string; operator: string; value: string };
export type ChartKind = 'bar' | 'line' | 'donut' | 'number';
export type ViewWidget = { kind: ChartKind; aggregate?: number };
export type ViewSettings = {
  kind: 'table' | 'list' | 'gallery' | 'board' | 'calendar' | 'timeline' | 'map' | 'feed' | 'dashboard' | ChartKind; name: string; search: string; matchAny: boolean;
  filters: ViewRule[]; sorts: ViewRule[]; groupBy?: string; dateBy?: string; locationBy?: string;
  aggregates?: ViewRule[]; colors?: ViewRule[]; widgets?: ViewWidget[];
};
export type DatabaseView = { id: string; shared: boolean; missingMetric?: boolean; settings: ViewSettings };
export type Sprint = { id: string; name: string; startsOn: string; endsOn: string; state: 'planned' | 'active' | 'closed' };
export type RowRepeat = {
  frequency: 'daily' | 'weekly' | 'monthly'; day: number; minute: number;
  state: 'active' | 'paused' | 'failed'; nextAt: string | null; lastAt: string | null;
  mine: boolean; failure: 'save' | 'access' | null; refreshMs: number | null;
};
export type RowTemplate = { repeat?: RowRepeat; id: string; name: string; title: string; body: string; fields: { propertyId: string; value: string }[] };
export type AutomationDraft = { name: string; watchId?: string | null; fieldId?: string | null; argument: string; templateId?: string; dueMinute?: number; notify?: 'creator' | 'assignee'; assigneeId?: string };
export type Automation = AutomationDraft & {
  id: string; mine: boolean; paused: boolean; templateChanged?: boolean;
  runs: { rowId: string; createdRowId?: string; dueOn?: string; at: string; eventSeq: number; attemptSeq: number; failure: 'save' | 'access' | null;
    retryable: boolean; previousDefinition: boolean }[];
};
export type DatabaseChange =
  | ({ action: 'saveAutomation'; ruleId?: string } & AutomationDraft)
  | { action: 'changeAutomation'; ruleId: string; transition: 'pause' | 'resume' | 'remove' | 'retry'; attemptSeq?: number }
  | { action: 'setRowRepeat'; templateId: string; frequency: RowRepeat['frequency']; day: number; minute: number }
  | { action: 'changeRowRepeat'; templateId: string; transition: 'pause' | 'resume' | 'retry' | 'remove' }
  | ({ action: 'saveRowTemplate'; templateId?: string } & Omit<RowTemplate, 'id' | 'repeat'>)
  | { action: 'deleteRowTemplate'; templateId: string }
  | { action: 'applyRowTemplate'; templateId: string; pageId: string }
  | { action: 'saveSprint'; sprintId?: string; name: string; startsOn: string; endsOn: string }
  | { action: 'changeSprint'; sprintId: string; transition: 'start' | 'finish' | 'delete' }
  | { action: 'assignSprint'; sprintId: string | null; rowId: string }
  | ({ action: 'setTaskLink'; rowId: string; active: boolean } & TaskLink)
  | { action: 'setReaction'; rowId: string; kind: ReactionKind; active: boolean }
  | { action: 'saveView'; viewId?: string; shared: boolean; settings: ViewSettings }
  | { action: 'deleteView'; viewId: string; shared: boolean; confirm: true }
  | ({ action: 'saveButton'; propertyId?: string; name: string } & ButtonDefinition)
  | { action: 'runButton'; propertyId: string; rowId: string; confirm: true }
  | { action: 'verifyRow'; propertyId: string; rowId: string; expiresOn: string }
  | { action: 'cancelVerification'; propertyId: string; rowId: string }
  | { action: 'saveCalculation'; propertyId?: string; kind: 'formula' | 'rollup'; name: string; expression: string; inputIds: string[] }
  | { action: 'deleteCalculation'; propertyId: string; confirm: true }
  | { action: 'createRelation'; targetId: string; name: string; inverseName: string }
  | { action: 'editRelation'; targetId: string; propertyId: string; name: string; inverseName: string }
  | { action: 'deleteRelation'; targetId: string; propertyId: string; confirm: true }
  | { action: 'changeRelations'; propertyId: string; rowId: string; add: string[]; remove: string[] }
  | { action: 'linkSource' | 'unlinkSource'; targetId: string }
  | { action: 'moveSource'; targetId: string; destinationId: string }
  | { action: 'setInline'; inline: boolean }
  | { action: 'setRowAccess'; rowId: string; memberId: string; mode: AccessMode }
  | { action: 'setColumnAccess'; propertyId: string; memberId: string; mode: AccessMode }
  | { action: 'setSharedStructure'; editable: boolean }
  | { action: 'setStructureLock'; locked: boolean }
  | { action: 'createProperty'; kind: PropertyKind; name: string; options?: OptionDraft[] }
  | { action: 'renameProperty'; propertyId: string; name: string; options?: OptionDraft[] }
  | { action: 'moveProperty'; propertyId: string; position: number }
  | { action: 'deleteProperty'; propertyId: string; confirm: true }
  | { action: 'setValue'; propertyId: string; rowId: string; value: PropertyValue }
  | { action: 'clearValue'; propertyId: string; rowId: string };
export type PageStyle = {
  icon: 'none' | 'book' | 'leaf' | 'star' | 'flag' | 'bulb';
  cover: 'none' | 'sea' | 'forest' | 'sunset';
  font: 'default' | 'serif' | 'mono';
  width: 'normal' | 'narrow' | 'wide';
};
export type PageOperation =
  | { action: 'setPageStyle'; style: PageStyle }
  | { action: 'setWiki'; enabled: boolean }
  | { action: 'assignWiki'; choice: string | null }
  | { action: 'verifyWiki'; expiresOn: string }
  | { action: 'cancelWikiVerification' }
  | { action: 'uploadCell'; file: File; rowId: string; propertyId: string; sourceId: string; inline?: boolean; linked?: boolean }
  | { action: 'database'; linked?: boolean; inline?: boolean; sourceId: string; change: DatabaseChange }
  | { action: 'setPageState'; id: string; state: PageState }
  | { action: 'createRow'; linked?: boolean; inline?: boolean; id: string; sourceId: string; title: string }
  | { action: 'createDatabase'; inline?: boolean; id: string; title: string }
  | { action: 'createPage'; id: string; title: string }
  | { action: 'duplicatePage'; id: string; title: string; includeData?: boolean }
  | { action: 'renamePage'; title: string }
  | { action: 'movePage'; parentId: string | null; position: number };
export type Operation =
  | import('./synced').SyncOperation
  | import('./layout').LayoutOperation
  | PageOperation
  | { action: 'setBookmark'; title: string; url: string }
  | Replace
  | Batch
  | Markdown
  | Paste
  | import('./attachments').Attach
  | { action: 'setMediaDescription'; description: string }
  | ({ action: 'setImage' } & import('./images').ImageDescription)
  | {
      action: 'formatRanges';
      ranges: { blockId: string; start: number; end: number }[];
      kind: string;
      value?: string;
      remove: boolean;
    }
  | { action: 'setSource'; kind: SourceKind; text: string; language?: string }
  | { action: 'setTable'; cells: string[][] }
  | {
      action: 'mention';
      start: number;
      end: number;
      kind: 'date' | 'page';
      value: string;
      label: string;
    }
  | { action: 'format'; start: number; end: number; kind: string; value?: string; remove: boolean }
  | { action: 'setChecked'; checked: boolean }
  | { action: 'convert'; kind: string }
  | { action: 'move'; position: number }
  | { action: 'split'; offset: number }
  | { action: 'add' | 'delete' | 'duplicate' | 'indent' | 'outdent' };

// 이동 대상은 같은 부모 아래 있는 형제 블록의 문서 내 위치다.
function neighbor(list: Paragraph[], index: number, step: 1 | -1) {
  for (let i = index + step; i >= 0 && i < list.length; i += step) {
    if (list[i].parentId === list[index].parentId) return i;
    if (list[i].depth < list[index].depth) break;
  }
  return -1;
}

export function controls(
  documentId:string,
  editor: HTMLElement,
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  mention: (p: Paragraph) => void,
  table: (p: Paragraph) => void,
  source: OpenSource,
  format: (rows: Paragraph[]) => void,
  pick: (p: Paragraph, accept?: string) => void,
  bookmark: (p: Paragraph) => void,
  importFile: (p: Paragraph) => void,
) {
  const visible = () => ordered().filter((p) => !p.row.hidden && !isLayout(p.row.dataset.kind));
  const selection = blockSelection(editor, visible, issue, locked, format);
  let menu: HTMLDivElement | undefined;
  let dragging: Paragraph | undefined;
  // 문단이 화면보다 길어도 모바일 서식 메뉴의 첫 항목이 보이게 한다.
  function placeMobileMenu() {
    if (!menu) return;
    const viewport = window.visualViewport;
    const width = viewport?.width ?? innerWidth;
    const height = viewport?.height ?? innerHeight;
    const margin = Math.max(4, (width - 440) / 2);
    menu.style.left = ((viewport?.offsetLeft ?? 0) + margin) + 'px';
    menu.style.width = (width - 2 * margin) + 'px';
    menu.style.bottom = Math.max(0, innerHeight - height - (viewport?.offsetTop ?? 0)) + 'px';
    menu.style.maxHeight = Math.min(420, height - 8) + 'px';
  }
  function close() {
    selection.reset();
    window.removeEventListener('resize', placeMobileMenu);
    window.visualViewport?.removeEventListener('resize', placeMobileMenu);
    window.visualViewport?.removeEventListener('scroll', placeMobileMenu);
    menu?.remove();
    menu = undefined;
    editor
      .querySelector('.block-handle[aria-expanded=true]')
      ?.setAttribute('aria-expanded', 'false');
    document.removeEventListener('pointerdown', outside, true);
    document.removeEventListener('focusin', outside, true);
  }
  function outside(e: Event) {
    if (e.target instanceof Node && !menu?.contains(e.target)) close();
  }
  function open(p: Paragraph, handle: HTMLButtonElement, mode: 'block' | 'search' | 'mobile' = 'block') {
    close();
    if (locked() || !p.view.editable || p.composing) return;
    const list = ordered();
    const index = list.indexOf(p);
    if (index < 0) return;
    const box = document.createElement('div');
    menu = box;
    box.className = 'block-menu';
    box.setAttribute('role', 'menu');
    box.setAttribute('aria-label', label('블록 명령', 'Block commands'));
    const heading = document.createElement('strong');
    heading.textContent = label('블록 종류', 'Block type');
    box.append(heading);
    const aliases = new Map<HTMLButtonElement, string[]>();
    const terms = new Map<string, string[]>();
    function command(ko: string, en: string, ...extra: string[]) {
      const name = label(ko, en);
      terms.set(name, [ko, en, ...extra]);
      return name;
    }
    function option(
      icon: string,
      name: string,
      op:
        | Operation
        | SourceKind
        | 'remember'
        | 'select'
        | 'mention'
        | 'table'
        | 'file'
        | 'importFile'
        | 'video'
        | 'audio'
        | 'bookmark',
      disabled = false,
    ) {
      if (
        p.row.dataset.kind === 'synced' &&
        (typeof op === 'string' || !['move','delete','add','duplicate'].includes(op.action))
      ) return;
      const el = button('', name);
      aliases.set(el, terms.get(name) ?? [name]);
      const marker = document.createElement('span');
      marker.textContent = icon;
      marker.setAttribute('aria-hidden', 'true');
      el.append(marker, name);
      el.setAttribute('role', 'menuitem');
      const populated =
        typeof op !== 'string' && op.action === 'convert' && p.cells?.some((r) => r.some(Boolean));
      el.disabled =
        disabled ||
        !!populated ||
        ((p.row.dataset.kind === 'attachment' || p.row.dataset.kind === 'bookmark') &&
          typeof op !== 'string' &&
          op.action === 'convert') ||
        (isSource(p.row.dataset.kind) &&
          typeof op !== 'string' &&
          op.action === 'convert' &&
          op.kind !== 'paragraph');
      if (typeof op === 'string' && (isSource(op) || op === 'importFile') && disabled)
        el.title = label(
          '하위 블록이 없는 빈 본문에서 시작하세요.',
          'Start from an empty paragraph without children.',
        );
      if (populated)
        el.title = label(
          '내용이 있는 표는 변환할 수 없습니다.',
          'Clear the table before converting.',
        );
      if (op === 'table' && disabled)
        el.title = label(
          '하위 블록이 없는 빈 본문에서만 표를 만들 수 있습니다.',
          'Use an empty paragraph without children.',
        );
      if (disabled && typeof op !== 'string' && op.action === 'convert' && isEmptyBlock(op.kind)) {
        el.title = label(
          '하위 블록이 없는 빈 문단에서만 사용할 수 있습니다.',
          'Use an empty block without children.',
        );
      }
      if (typeof op !== 'string' && op.action === 'convert' && p.row.dataset.kind === op.kind)
        el.dataset.selected = 'true';
      el.onclick = () => {
        close();
        if (op === 'remember') return remember(documentId, p);
        if (op === 'bookmark') return bookmark(p);
        if (op === 'video' || op === 'audio') return pick(p, op + '/*');
        if (op === 'file') return pick(p);
        if (op === 'importFile') return importFile(p);
        if (op === 'table') return table(p);
        if (op === 'mention') return mention(p);
        if (op === 'select') return selection.toggle(p);
        if (typeof op === 'string') return source(p, op);
        if (p.leaf) p.focus(0);
        else p.view.focus();
        issue(p, op);
      };
      box.append(el);
    }
    option('¶', command('본문', 'Paragraph'), { action: 'convert', kind: 'paragraph' });
    for (let n = 1; n <= 4; n++)
      option('H' + n, command('제목 ' + n, 'Heading ' + n, 'h' + n), {
        action: 'convert',
        kind: 'heading' + n,
      });
    option('•', command('글머리 목록', 'Bulleted list'), { action: 'convert', kind: 'bullet' });
    option('❝', command('인용', 'Quote'), { action: 'convert', kind: 'quote' });
    option('1.', command('번호 목록', 'Numbered list'), { action: 'convert', kind: 'numbered' });
    option('☑', command('체크리스트', 'Checklist', '할 일', 'todo'), {
      action: 'convert',
      kind: 'checklist',
    });
    option('▸', command('토글', 'Toggle'), { action: 'convert', kind: 'toggle' });
    option(
      '▦',
      command('일반 표', 'Simple table', '표', 'table'),
      'table',
      !p.cells &&
        (p.row.dataset.kind !== 'paragraph' || !!p.text || list[index + 1]?.parentId === p.id),
    );
    option(
      '↗',
      label('웹 북마크', 'Web bookmark'),
      'bookmark',
      p.row.dataset.kind !== 'bookmark' &&
        (p.row.dataset.kind !== 'paragraph' || !!p.text || list[index + 1]?.parentId === p.id),
    );
    const empty =
      p.row.dataset.kind === 'paragraph' && !p.text && list[index + 1]?.parentId !== p.id;
    option(
      '☰',
      command('목차', 'Table of contents', 'toc'),
      { action: 'convert', kind: 'toc' },
      !empty,
    );
    option(
      '</>',
      command('코드 블록', 'Code block'),
      'code',
      !empty && p.row.dataset.kind !== 'code',
    );
    option(
      '∑',
      command('수식', 'Equation', 'math'),
      'math',
      !empty && p.row.dataset.kind !== 'math',
    );
    option(
      '◇',
      command('Mermaid 다이어그램', 'Mermaid diagram', '머메이드'),
      'mermaid',
      !empty && p.row.dataset.kind !== 'mermaid',
    );
    option('ⓘ', command('콜아웃', 'Callout'), { action: 'convert', kind: 'callout' });
    option(
      '―',
      command('구분선', 'Divider'),
      { action: 'convert', kind: 'divider' },
      Boolean(p.text) || list[index + 1]?.parentId === p.id,
    );
    if (p.row.dataset.kind === 'paragraph') {
      const source = remembered(documentId);
      option('↗', command('동기화 원본 선택', 'Select sync source'), 'remember');
      option(
        '↔',
        command('동기화 연결', 'Link synced block'),
        { action: 'linkSynced', source },
        !empty || !source || source === p.id,
      );
    }
    option('◫', command('다단 배치', 'Columns', '2단'), { action: 'wrapColumns' }, !!p.parentId);
    option('▤', command('탭 묶음', 'Tabs', '탭'), { action: 'wrapTabs' }, !!p.parentId);
    const panel = list.find((row) => row.id === p.parentId && isLayout(row.row.dataset.kind));
    const onlyBody = !!panel && list.filter((row) => row.parentId === panel.id).length === 1;
    const actions = document.createElement('strong');
    actions.textContent = label('블록 편집', 'Edit block');
    box.append(actions);
    option('@', command('날짜·페이지 멘션', 'Date or page mention'), 'mention', p.leaf);
    option('▶', command('동영상', 'Video', '영상', '비디오', 'mp4', 'webm'), 'video');
    option('♫', command('오디오', 'Audio', '음성', '음원', '음악', 'mp3', 'wav'), 'audio');
    option('＋', command('파일 첨부', 'Attach file', '이미지', 'image', 'pdf'), 'file');
    option(
      '⇥',
      p.cells
        ? command('파일에서 행 추가', 'Append rows from file', 'csv', 'tsv', '가져오기')
        : command('파일 가져오기', 'Import file', 'txt', 'md', 'markdown', 'csv', 'tsv', '가져오기'),
      'importFile',
      !empty && !p.cells,
    );
    option('+', command('아래에 추가', 'Add below'), { action: 'add' });
    option('⧉', command('복제', 'Duplicate'), { action: 'duplicate' });
    const up = neighbor(list, index, -1),
      down = neighbor(list, index, 1);
    option('↑', command('위로 이동', 'Move up'), { action: 'move', position: up }, up < 0);
    option('↓', command('아래로 이동', 'Move down'), { action: 'move', position: down }, down < 0);
    option('→', command('들여쓰기', 'Indent'), { action: 'indent' }, up < 0 || list[up].leaf);
    option('←', command('내어쓰기', 'Outdent'), { action: 'outdent' }, !p.parentId || !!panel);
    option('−', command('삭제', 'Delete'), { action: 'delete' }, list.length === 1 || onlyBody);
    option('☑', command('여러 블록 선택', 'Select blocks'), 'select');
    for (const dest of list) {
      const type = dest.row.dataset.kind;
      if ((type === 'tab' || type === 'column') && dest.id !== p.parentId) {
        const noun = type === 'tab' ? label('탭', 'tab') : label('단', 'column');
        option(
          '↳',
          label(dest.text + ' ' + noun + '으로 이동', 'Move to ' + noun + ' ' + dest.text),
          { action: 'moveIntoPanel', panel: dest.id },
          onlyBody,
        );
      }
    }
    function cancel() {
      close();
      if (p.leaf) p.focus(0);
      else p.view.focus();
    }
    box.onkeydown = (e) => {
      const buttons = [...box.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
      const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (e.key === 'Escape') {
        cancel();
        e.preventDefault();
      }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        buttons[
          (current + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
        ].focus();
      }
    };
    handle.setAttribute('aria-expanded', 'true');
    p.row.append(box);
    if (mode === 'mobile') {
      box.classList.add('mobile-block-menu');
      placeMobileMenu();
      window.addEventListener('resize', placeMobileMenu);
      window.visualViewport?.addEventListener('resize', placeMobileMenu);
      window.visualViewport?.addEventListener('scroll', placeMobileMenu);
    } else {
      const rect = p.row.getBoundingClientRect();
      const below = window.innerHeight - rect.bottom - 16;
      if (below < 300 && rect.top > below) {
        box.style.bottom = '100%';
        box.style.maxHeight = Math.max(110, rect.top - 16) + 'px';
      } else {
        box.style.top = '100%';
        box.style.maxHeight = Math.max(110, below) + 'px';
      }
    }
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('focusin', outside, true);
    if (mode === 'search') slashSearch(box, aliases, cancel);
    else box.querySelector('button')?.focus({ preventScroll: true });
  }
  function attach(p: Paragraph) {
    const row = p.row;
    const handle = button('⠿', label('블록 메뉴', 'Block menu'));
    handle.className = 'block-handle';
    handle.setAttribute('aria-haspopup', 'menu');
    handle.setAttribute('aria-expanded', 'false');
    selection.bind(p, handle, () => open(p, handle));
    handle.draggable = true;
    handle.ondragstart = (e) => {
      if (locked() || p.composing) {
        e.preventDefault();
        return;
      }
      dragging = p;
      e.dataTransfer?.setData('application/x-naru-block', p.id);
      e.dataTransfer?.setDragImage(row, 0, 0);
    };
    handle.ondragend = () => {
      dragging = undefined;
      editor.querySelectorAll('.block-target').forEach((r) => r.classList.remove('block-target'));
    };
    row.addEventListener(
      'dragover',
      (e) => {
        if (!dragging || dragging === p || dragging.parentId !== p.parentId) return;
        e.preventDefault();
        e.stopPropagation();
        row.classList.add('block-target');
      },
      true,
    );
    row.ondragleave = () => row.classList.remove('block-target');
    row.addEventListener(
      'drop',
      (e) => {
        if (!dragging) return;
        e.preventDefault();
        e.stopPropagation();
        row.classList.remove('block-target');
        if (dragging !== p && dragging.parentId === p.parentId)
          issue(dragging, { action: 'move', position: ordered().indexOf(p) });
        dragging = undefined;
      },
      true,
    );
    row.prepend(handle);
    // IBus와 Chromium은 한 번의 조합 확정 키를 Process(229)와 Enter로 두 번 보낼 수 있다.
    // 같은 물리 키와 시각의 재전달만 막아 바로 다음 Enter는 문단 분할에 쓸 수 있게 한다.
    let imeEnter: KeyboardEvent | undefined;
    row.addEventListener('keyup', () => (imeEnter = undefined), true);
    row.addEventListener(
      'beforeinput',
      (event) => {
        if (
          !p.view.dom.contains(event.target as Node) ||
          !p.view.editable ||
          event.isComposing ||
          p.composing
        )
          return;
        if (
          event.inputType === 'insertText' &&
          event.data === '/' &&
          !p.text &&
          !locked() &&
          event.cancelable
        ) {
          event.preventDefault();
          event.stopPropagation();
          open(p, handle, 'search');
          return;
        }
        if (event.inputType === 'insertParagraph' && p.view.state.selection.empty) {
          event.preventDefault();
          event.stopPropagation();
          issue(p, { action: 'split', offset: p.view.state.selection.from - 1 });
        }
      },
      true,
    );
    row.addEventListener(
      'keydown',
      (e) => {
        const previous = imeEnter;
        imeEnter = undefined;
        if (
          (p.view.dom.contains(e.target as Node) || e.target instanceof HTMLInputElement) &&
          (e.code === 'Enter' || e.code === 'NumpadEnter')
        ) {
          if (e.isComposing && e.keyCode === 229) {
            imeEnter = e;
          } else if (
            e.key === 'Enter' &&
            previous?.code === e.code &&
            previous.timeStamp === e.timeStamp
          ) {
            e.preventDefault();
            e.stopPropagation();
            return;
          }
        }
        if (
          (!p.view.dom.contains(e.target as Node) &&
            !(
              e.target instanceof Element &&
              e.target.matches('.doc-toc,.doc-divider,.doc-table,.doc-source')
            )) ||
          !p.view.editable ||
          e.isComposing ||
          p.composing ||
          e.keyCode === 229
        )
          return;
        const selection = p.view.state.selection;
        const index = ordered().indexOf(p);
        if (index < 0 && e.key !== 'Enter') return;
        function consume() {
          e.preventDefault();
          e.stopPropagation();
        }
        const inPanel = p.depth === 2 && p.row.closest('.layout-panel');
        if (e.key === 'Tab' && e.shiftKey && inPanel) return;
        if (e.key === 'Tab' && p.row.dataset.kind === 'toc') return;
        if (e.key === 'Tab' && !e.metaKey && !e.ctrlKey && !e.altKey && !locked()) {
          const list = ordered(),
            prev = neighbor(list, index, -1);
          if (e.shiftKey ? p.parentId !== null : prev >= 0 && !list[prev].leaf) {
            consume();
            issue(p, { action: e.shiftKey ? 'outdent' : 'indent' });
          }
        } else if (e.key === '/' && !p.text && !e.metaKey && !e.ctrlKey && !locked()) {
          consume();
          open(p, handle, 'search');
        } else if (e.key === 'Enter' && isSource(p.row.dataset.kind)) {
          consume();
          source(p, p.row.dataset.kind);
        } else if (e.key === 'Enter' && p.cells) {
          consume();
          table(p);
        } else if (e.key === 'Enter' && isEmptyBlock(p.row.dataset.kind)) {
          consume();
          issue(p, { action: 'add' });
        } else if (
          e.key === 'Enter' &&
          (e.ctrlKey || e.metaKey) &&
          p.row.dataset.kind === 'checklist'
        ) {
          consume();
          if (!locked()) issue(p, { action: 'setChecked', checked: !p.checked });
        } else if (
          e.key === 'Enter' &&
          (e.ctrlKey || e.metaKey) &&
          p.row.dataset.kind === 'toggle'
        ) {
          consume();
          p.row.querySelector<HTMLButtonElement>('.doc-toggle')?.click();
        } else if (e.key === 'Enter' && !e.shiftKey && selection.empty) {
          consume();
          issue(p, { action: 'split', offset: selection.from - 1 });
        } else if (
          e.key === 'Backspace' &&
          !isSource(p.row.dataset.kind) &&
          !p.cells &&
          !p.text &&
          index > 0 &&
          !locked()
        ) {
          consume();
          if (!inPanel || ordered().some((row) => row !== p && row.parentId === p.parentId))
            issue(p, { action: 'delete' });
        } else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
          consume();
          const position = neighbor(ordered(), index, e.key === 'ArrowUp' ? -1 : 1);
          if (position >= 0 && position < ordered().length) issue(p, { action: 'move', position });
        } else if (
          (e.key === 'ArrowUp' || e.key === 'ArrowDown') &&
          selection.empty &&
          !e.shiftKey &&
          !e.ctrlKey &&
          !e.metaKey
        ) {
          const up = e.key === 'ArrowUp';
          const list = visible();
          const other = list[list.indexOf(p) + (up ? -1 : 1)];
          if (other && selection.from === (up ? 1 : p.text.length + 1)) {
            consume();
            other.focus(up ? other.text.length : 0);
          }
        }
      },
      true,
    );
  }
  return {
    attach,
    close,
    format(p: Paragraph) {
      const handle = p.row.querySelector<HTMLButtonElement>('.block-handle');
      if (handle) open(p, handle, 'mobile');
    },
  };
}
