import { layoutAction } from './layout';
import { contentBlocks } from './content';
import {
  bindHistory,
  type HistoryAction,
  type HistoryControls,
  type HistoryTarget,
} from './history';
import {
  controls,
  type Operation,
  type PageOperation,
  type ButtonDefinition,
  type PropertyKind,
  type PropertyValue,
  type OptionDraft,
  type PageState,
  type Replace,
} from './commands';
import { ApiError, change, get, getSession } from '../api';
import { isEmptyBlock, isSource } from './paragraph';
import { bindFileImport } from './fileImport';
import { bindBookmarks } from './bookmarks';
import { bindSources } from './source';
import { bindTables } from './table';
import { bindMentions } from './mentions';
import { bindDescriptions, type ImageDescription } from './images';
import { bindAttachments, upload, type Attachment } from './attachments';
import { bindPaste } from './paste';
import { bindMarkdown } from './markdown';
import { bindCursors } from './cursors';
import { bindFormatting } from './formatting';
import { Paragraph, type InlineMark, type LocalEdit } from './paragraph';

export type PresentationView = {
  rows: Paragraph[];
  path: string;
  canStart: () => boolean;
};
export type FindControls = {
  rows: Paragraph[];
  editable: boolean;
  reveal: (p: Paragraph) => void;
  replace: (p: Paragraph, op: Replace) => boolean;
  result?: 'stale' | 'invalid' | 'done';
};
export type Property = {
  button?: ButtonDefinition;
  expression?: string;
  inputIds?: string[];
  canRollup?: boolean;
  targetId?: string;
  inverseId?: string;
  inverseName?: string;
  id: string;
  name: string;
  kind: PropertyKind;
  options?: (OptionDraft & { id: string })[];
  readOnly?: boolean;
};
export type Page = {
  myTask?: boolean;
  automations?: import('./commands').Automation[];
  rowTemplates?: import('./commands').RowTemplate[];
  sprints?: import('./commands').Sprint[];
  sprintId?: string;
  taskLinks?: import('./commands').TaskLink[];
  reactions?: { kind: import('./commands').ReactionKind; count: number; mine: boolean }[];
  views?: import('./commands').DatabaseView[];
  verifications?: Record<string, { actor: string; at: string; expiresOn: string; expired: boolean; cancelled: boolean; remainingMs?: number }>;
  buttonRuns?: Record<string, { actor: string; at: string; executionId: string; fieldId: string; createdRowId?: string }[]>;
  linkedSourceIds?: string[];
  inline?: boolean;
  rowsLimited?: boolean;
  rowReadOnly?: boolean;
  columnsLimited?: boolean;
  protectedBranch?: boolean;
  sharedStructureEditable?: boolean;
  structureLocked?: boolean;
  properties?: Property[];
  values?: Record<string, PropertyValue>;
  files?: Record<string, Attachment>;
  sourceId?: string;
  titlePropertyId?: string;
  rowId?: string;
  state: PageState;
  id: string;
  parentId: string | null;
  title: string;
  position: number;
};
export type AssigneeChoice = { label: string; choice: string };
export type WikiAssignment = {
  id: string;
  assignee: string;
  mine: boolean;
  expiresOn: string | null;
  remainingMs: number | null;
};
type Wiki = { assignments: WikiAssignment[]; choices: AssigneeChoice[] };
type ReviewAccess = { canComment?: boolean; canSuggest?: boolean };
export type LivePerson = { name: string | null; mine: boolean; connections: number };
export type MobileCommand = 'add' | 'format' | 'checklist' | 'undo';
export type PageControls = ReviewAccess & {
  pageStyle?: import('./commands').PageStyle;
  input: (node: HTMLElement) => {
    composing: boolean;
    checklist: boolean;
    disabled: boolean;
    run: (command: MobileCommand) => void;
  } | undefined;
  wiki?: Wiki;
  sessionId: string;
  assignees: (rowId: string, propertyId: string, name: string | null, signal: AbortSignal, sourcePage?: string) => Promise<AssigneeChoice[]>;
  rowSeq: number;
  columnSeq: number;
  checkingColumns?: boolean;
  isOwner: boolean;
  canManagePages: boolean;
  pageState: PageState;
  canLeave: () => boolean;
  unsaved: () => boolean;
  inactivePages: Page[];
  pages: Page[];
  canEdit: boolean;
  headSeq: number;
  run: (op: PageOperation, done?: (error?: string) => void) => boolean;
};
export type Snapshot = ReviewAccess & {
  pageStyle?: import('./commands').PageStyle;
  wiki?: Wiki;
  rowSeq?: number;
  columnSeq?: number;
  pageState?: PageState;
  canManagePages?: boolean;
  inactivePages?: Page[];
  pages?: Page[];
  driveFileId: string;
  title: string;
  isOwner: boolean;
  headSeq: number;
  canEdit: boolean;
  fullSnapshot: boolean;
  undo: HistoryTarget | null;
  redo: HistoryTarget | null;
  blocks: {
    synced?:import('./synced').Synced;
    blockId: string;
    lastSeq: number;
    parentId: string | null;
    kind: string;
    marks: InlineMark[];
    language?: string;
    attachment?: Attachment;
    media?: import('./media').Media;
    image?: ImageDescription;
    cells?: string[][];
    checked: boolean;
    text: string;
  }[];
};
type Pending = {
  paragraph: Paragraph;
  after: string;
  payload: string;
  approved?: number;
  rejected?: boolean;
};

type StructuralEdit = {
  done?: (error?: string) => void;
  source: Paragraph;
  operation: Operation | { action: HistoryAction; targetSeq: number };
  history?: HistoryTarget;
  sourceText: string;
  beforeText?: string;
  draft?: Paragraph;
  deleting?: Map<Paragraph, string>;
  formatting?: Map<Paragraph, string>;
  payload?: string;
  receipt?: { seq: number; createdBlockId: string | null };
};

export type ConflictCopy = { documentId: string; title: string };
export type State = '저장 중' | '저장됨' | '보기 전용' | '연결 종료' | '저장 보류' | '재연결 중';
export function mountEditor(
  editor: HTMLElement,
  id: string,
  sessionId: string,
  onOpen: (snapshot: Snapshot) => void,
  report: (state: State) => void,
  onRemote?: (target: number | undefined) => void,
  dirtyTitle?: () => boolean,
  showHistory?: (state: HistoryControls) => void,
  showFind?: (state: FindControls) => void,
  showPresentation?: (view: PresentationView) => void,
  pages?: {
    pageId?: string;
    previousSeq?: number;
    update: (controls: PageControls) => void;
    conflict: (copy: ConflictCopy | 'saving' | undefined) => void;
    presence: (people: LivePerson[]) => void;
    clearReview: () => void;
    redact: (seq: number, rowSeq: number, verified?: Snapshot) => void;
    reopen: () => void;
    warn: (reason: 'conflict' | 'pending') => void;
  },
) {
  const pageId = pages?.pageId;
  const path = '/docs/documents/' + encodeURIComponent(id);
  const abort = new AbortController();
  const paragraphs = new Map<string, Paragraph>();
  let socket: WebSocket | undefined;
  let presenceTimer: number | undefined;
  function clearPresence() {
    cursors?.disconnect();
    window.clearTimeout(presenceTimer);
    pages?.presence([]);
  }

  let head = -1,
    target = -1;
  let canManagePages = false;
  let canEdit = false,
    busy = false,
    stopped = false,
    conflict = false;
  let pending: Pending | undefined;
  let task: StructuralEdit | undefined;
  const queued: StructuralEdit[] = [];
  let history: Pick<Snapshot, 'undo' | 'redo'> = { undo: null, redo: null };
  let undoAfterSave = false;
  let refresh = false;
  let expiryTimer: number | undefined;
  let checkExpiry = false;
  // 본문 순번이 그대로인 보기 권한 변경도 재조회한다. 이전 조회 중 도착한 신호는 남긴다.
  let reviewVersion = 0;
  let reviewed = 0;
  let watchingWiki = false;
  document.addEventListener('visibilitychange', () => {
    if (watchingWiki && !document.hidden) {
      checkExpiry = true;
      schedule(0);
    }
  }, { signal: abort.signal });
  let superseded: HistoryControls['superseded'];
  const drafts = () => [task, ...queued].flatMap((op) => (op?.draft ? [op.draft] : []));
  const ordered = () => [...paragraphs.values()];
  const locked = () => stopped || conflict || refresh || undoAfterSave || Boolean(task) || !canEdit;
  const mentions = bindMentions(editor, path, ordered, issue, locked, abort.signal);
  const blockLocked = () => locked() || ordered().some((p) => p.composing);
  const bookmarks = bindBookmarks(issue, blockLocked, abort.signal);
  const sources = bindSources(issue, blockLocked, abort.signal);
  const descriptions = bindDescriptions(issue, blockLocked, abort.signal);
  const tables = bindTables(issue, blockLocked, abort.signal);
  const formatting = bindFormatting(
    editor,
    ordered,
    issue,
    blockLocked,
    abort.signal,
    mentions.open,
  );
  const cursors = pages
    ? bindCursors(
        editor,
        paragraphs,
        () => head >= Math.max(columnSeq, rowSeq) && viewReady(head),
        formatting.multiple,
        abort.signal,
      )
    : undefined;
  const attachments = bindAttachments(editor, ordered, issue, blockLocked, abort.signal);
  const imports = bindFileImport(abort.signal);
  const tools = controls(
    id,
    editor,
    ordered,
    issue,
    locked,
    mentions.open,
    tables.open,
    sources.open,
    formatting.blocks,
    attachments.pick,
    bookmarks.open,
    openImport,
  );
  const content = contentBlocks(
    ordered,
    issue,
    () => stopped || conflict || refresh || undoAfterSave || Boolean(task),
    tables.open,
    sources.open,
    descriptions.open,
    bookmarks.open,
    path,
    abort.signal,
  );
  let rejected: FindControls['result'];
  // 클릭 직전에도 화면을 만든 순번과 가장 최근에 수신한 순번을 대조한다.
  function viewReady(seq: number) {
    return (
      socket?.readyState === WebSocket.OPEN &&
      seq === head &&
      head >= target &&
      !stopped &&
      !conflict &&
      !refresh &&
      !undoAfterSave &&
      !unsaved()
    );
  }
  function openImport(p: Paragraph) {
    const seq = head;
    const connection = socket;
    // 미리보기 기준 표를 분리해 두고, 권한 재조회 때도 같은 셀인지 대조한다.
    const original = p.cells?.map((row) => row.slice());
    const baseline = JSON.stringify(original);
    const unchanged = (kind?: string, cells?: string[][]) =>
      original ? kind === 'table' && JSON.stringify(cells) === baseline : kind === 'paragraph';
    const ready = () =>
      viewReady(seq) &&
      !busy &&
      connection === socket &&
      reviewVersion === reviewed &&
      canEdit &&
      paragraphs.get(p.id) === p &&
      p.row.isConnected &&
      !p.row.hidden &&
      p.view.editable &&
      unchanged(p.row.dataset.kind, p.cells) &&
      !p.text &&
      !ordered().some((child) => child.parentId === p.id);

    imports.open(p, original, ready, async (operation, signal, done) => {
      try {
        // 미리보기 도중 바뀐 세션·권한·본문은 저장 대기열에 넣지 않는다.
        const snapshot = await read(-1, AbortSignal.any([signal, AbortSignal.timeout(8000)]));
        if (
          !ready() ||
          signal.aborted ||
          !snapshot.fullSnapshot ||
          !snapshot.canEdit ||
          snapshot.headSeq !== seq ||
          !snapshot.blocks.some((b) => b.blockId === p.id && b.text === '' && unchanged(b.kind, b.cells)) ||
          (original && operation.action !== 'setTable') ||
          snapshot.blocks.some((b) => b.parentId === p.id)
        )
          return false;
        const accepted = issue(p, operation, undefined, (error) => {
          if (!stopped && p.row.isConnected) p.view.setProps({ editable: () => canEdit });
          done(error);
        });
        if (accepted) p.view.setProps({ editable: () => false });
        return Boolean(accepted);
      } catch (error) {
        if (!signal.aborted && fatal(error)) deny();
        return false;
      }
    });
  }
  function publishView(result?: FindControls['result']) {
    const seq = head;
    const rows = ordered();
    showPresentation?.({
      rows,
      path,
      canStart: () => viewReady(seq),
    });
    showFind?.({
      rows,
      editable: canEdit,
      reveal: content.reveal,
      result,
      replace(p, op) {
        // 검색 결과를 표시한 순번에서만 교체한다. 전송 중 다른 입력과 섞이지 않게 한다.
        if (
          seq !== head ||
          target > head ||
          busy ||
          pending ||
          blockLocked() ||
          ordered().some((p) => p.dirty) ||
          !issue(p, op)
        )
          return false;
        pauseHistory();
        return true;
      },
    });
  }
  let lastControls: HistoryControls | undefined;
  function publishHistory() {
    if (stopped || !canEdit) return;
    const waiting = Boolean(task || pending || ordered().some((p) => p.dirty));
    const ready = !conflict && !refresh && !task?.history && !undoAfterSave;
    const controls = {
      superseded,
      undo: ready && (waiting || Boolean(history.undo)),
      redo: ready && !waiting && Boolean(history.redo),
      run: requestHistory,
    };
    if (
      lastControls?.undo === controls.undo &&
      lastControls.redo === controls.redo &&
      lastControls.superseded === controls.superseded
    )
      return;
    lastControls = controls;
    showHistory?.(controls);
  }
  function pauseHistory() {
    formatting.close();
    tools.close();
    for (const p of [...ordered(), ...drafts()]) p.view.setProps({ editable: () => false });
  }
  function requestHistory(action: HistoryAction) {
    const list = ordered();
    if (
      stopped ||
      !canEdit ||
      conflict ||
      refresh ||
      task?.history ||
      undoAfterSave ||
      !list.length ||
      [...list, ...drafts()].some((p) => p.composing)
    )
      return;
    if (task || pending || list.some((p) => p.dirty)) {
      // 확정 전의 입력을 먼저 저장하고 그 승인 건에 대해서만 실행 취소를 보낸다.
      if (action === 'undo') {
        undoAfterSave = true;
        pauseHistory();
        publishHistory();
        schedule(0);
      }
      return;
    }
    const item = history[action];
    if (!item || busy || head < target) return;
    beginHistory(action, item);
  }
  function beginHistory(action: HistoryAction, item: HistoryTarget) {
    superseded = undefined;
    const list = ordered();
    const source = paragraphs.get(item.blockId) ?? list[0];
    task = {
      source,
      sourceText: source.text,
      operation: { action, targetSeq: item.seq },
      history: item,
    };
    pauseHistory();
    publishHistory();
    report('저장 중');
    schedule(0);
  }
  bindHistory(editor, requestHistory, abort.signal);
  function resumeHistory(blockId?: string) {
    for (const p of ordered()) p.view.setProps({ editable: () => canEdit });
    if (blockId) {
      const focus = paragraphs.get(blockId) ?? ordered()[0];
      if (focus?.row.hidden) content.reveal(focus);
      focus?.focus(focus.text.length);
    }
  }
  // 모바일 버튼도 현재 문단과 기존 편집 명령을 사용한다. 아직 승인되지 않은
  // 문단은 서버 ID를 받기 전까지 구조를 바꾸지 않는다.
  const inputs = new WeakMap<HTMLElement, Paragraph>();
  const input: PageControls['input'] = node => {
    const p = inputs.get(node);
    if (!p || !node.isConnected || !canEdit || stopped || p.leaf || !p.view.editable) return;
    const disabled = () =>
      p.composing || blockLocked() || paragraphs.get(p.id) !== p || head < target ||
      socket?.readyState !== WebSocket.OPEN || !p.view.editable || p.row.hidden;
    return {
      composing: p.composing,
      checklist: p.row.dataset.kind === 'checklist',
      disabled: disabled(),
      run(command) {
        if (!node.isConnected || disabled() || document.querySelector('dialog:modal')) return;
        p.view.focus();
        if (command === 'undo') requestHistory('undo');
        else if (command === 'format') tools.format(p);
        else if (command === 'add') issue(p, { action: 'add' });
        else issue(p, {
          action: 'convert',
          kind: p.row.dataset.kind === 'checklist' ? 'paragraph' : 'checklist',
        });
      },
    };
  };
  function paragraph(id: string, text: string, seq: number) {
    const p = new Paragraph(
      editor,
      id,
      text,
      seq,
      canEdit,
      () => {
        if (!stopped && !conflict) {
          superseded = undefined;
          if (p.row.dataset.kind?.startsWith('heading')) content.refreshToc();
          report('저장 중');
          publishHistory();
          schedule();
        }
      },
      formatting.refresh,
    );
    if (canEdit) {
      inputs.set(p.view.dom, p);
      tools.attach(p);
      bindMarkdown(p, (operation, edit) => issue(p, operation, edit));
      bindPaste(p, (operation, edit) => issue(p, operation, edit));
    }
    return p;
  }
  function issue(
    source: Paragraph,
    operation: Operation,
    localEdit?: LocalEdit,
    done?: (error?: string) => void,
  ) {
    // 연속 Enter는 아직 블록 ID를 받지 않은 바로 앞 초안을 기준으로 차례로 처리한다.
    const previous = queued.at(-1) ?? task;
    const follow =
      (operation.action === 'split' || localEdit !== undefined) &&
      (previous?.draft === source ||
        (previous?.beforeText !== undefined && previous.source === source) ||
        (operation.action === 'split' &&
          previous?.operation.action === 'convert' &&
          previous.source === source));

    if (
      stopped ||
      conflict ||
      refresh ||
      undoAfterSave ||
      (!canEdit && !(canManagePages && operation.action === 'setPageState')) ||
      (!follow && (task || !paragraphs.has(source.id))) ||
      ordered().some((p) => p.composing)
    )
      return;
    const kind = source.row.dataset.kind;
    if(operation.action==='linkSynced' && (source.text||kind!=='paragraph'))return;
    if (operation.action === 'convert' && kind === operation.kind) return;
    if (operation.action === 'convert' && isEmptyBlock(operation.kind) && source.text) return;
    if (operation.action === 'add' || operation.action === 'split' || operation.action === 'attach')
      content.expand(source);
    tools.close();
    superseded = undefined;
    localEdit?.apply();
    const edit: StructuralEdit = {
      done,
      source,
      operation,
      sourceText: source.text,
      beforeText: localEdit?.before,
    };
    if (operation.action === 'formatRanges') {
      const selected = new Set(operation.ranges.map((r) => r.blockId));
      edit.formatting = new Map(
        ordered()
          .filter((p) => selected.has(p.id))
          .map((p) => [p, p.text]),
      );
      if (edit.formatting.size !== operation.ranges.length) return;
    }
    if (operation.action === 'batch' && operation.command === 'delete') {
      const ids = new Set(operation.ids);
      edit.deleting = new Map(
        ordered()
          .filter((p) => ids.has(p.id))
          .map((p) => [p, p.text]),
      );
      for (const p of edit.deleting.keys()) p.view.setProps({ editable: () => false });
    }
    if (task) queued.push(edit);
    else task = edit;
    if (
      operation.action === 'split' ||
      operation.action === 'add' ||
      operation.action === 'duplicate'
    ) {
      // 승인 대기 중 바로 다음 문단을 입력해도 초안은 서버 ID가 도착할 때까지 보관한다.
      const text =
        operation.action === 'split'
          ? source.text.slice(operation.offset)
          : operation.action === 'duplicate' && kind !== 'synced'
            ? source.text
            : '';
      const draft = paragraph('', text, head);
      draft.row.dataset.kind =
        operation.action === 'duplicate'
          ? kind
          : operation.action === 'split' &&
              kind &&
              ['bullet', 'numbered', 'checklist'].includes(kind)
            ? kind
            : 'paragraph';
      const list = ordered();
      const index = list.indexOf(source);
      let after = source;
      if (operation.action === 'duplicate') {
        for (let i = index + 1; i < list.length && list[i].depth > source.depth; i++)
          after = list[i];
      }
      const child =
        operation.action !== 'duplicate' &&
        index >= 0 &&
        (kind === 'toggle' || list[index + 1]?.parentId === source.id);
      draft.nest(child ? source.id : source.parentId, source.depth + (child ? 1 : 0));
      if (draft.leaf) draft.view.dom.hidden = true;
      after.row.after(draft.row);
      edit.draft = draft;
      draft.focus(operation.action === 'duplicate' ? text.length : 0);
    }
    if (
      operation.action === 'linkSynced' ||
      operation.action === 'delete' ||
      operation.action === 'setBookmark' ||
      operation.action === 'setSource' ||
      operation.action === 'setTable' ||
      operation.action === 'mention' ||
      operation.action === 'split' ||
      (operation.action === 'convert' && isEmptyBlock(operation.kind))
    )
      source.view.setProps({ editable: () => false });
    report('저장 중');
    publishHistory();
    schedule(0);
    return true;
  }
  function rebuild(snapshot: Snapshot, applied?: StructuralEdit) {
    tools.close();
    formatting.resetDrag();
    formatting.close();
    const focus = ordered().find((p) => p.view.hasFocus());
    const deletedIndex =
      applied?.deleting || applied?.operation.action === 'delete'
        ? ordered().indexOf(applied.source)
        : -1;
    const keep = new Set(snapshot.blocks.map((b) => b.blockId));
    const draft = applied?.draft;
    if (draft) {
      const id = applied.receipt?.createdBlockId;
      if (!id || !keep.has(id)) {
        hold();
        return;
      }
      draft.id = id;
      draft.seq = applied.receipt!.seq;
      paragraphs.set(id, draft);
    }
    for (const p of ordered()) {
      if (!keep.has(p.id)) {
        if (p.dirty) {
          hold();
          return;
        }
        p.destroy();
        paragraphs.delete(p.id);
      }
    }
    content.resetLayout();
    const previous = new Map(paragraphs);
    let cursor = 0;
    paragraphs.clear();
    for (const [i, b] of snapshot.blocks.entries()) {
      const p = previous.get(b.blockId) ?? paragraph(b.blockId, b.text, snapshot.headSeq);
      if (!p.dirty) {
        p.replace(b.text, snapshot.headSeq);
        p.applyMarks(b.marks ?? []);
      }
      p.row.dataset.kind = b.kind;
      p.row.id='block-'+b.blockId;
      if(b.synced){
        const source=b.synced;
        let origin=snapshot.pages?.find(page=>page.id===source.pageId);
        let insideRow=false;
        while(origin){
          if(origin.rowId){insideRow=true;break;}
          const parent=origin.parentId;
          origin=snapshot.pages?.find(page=>page.id===parent);
        }
        p.synced={...source,detachable:!insideRow||source.pageId===pageId,title:snapshot.pages?.find(page=>page.id===source.pageId)?.title??snapshot.title,
          href:'/docs/'+id+(source.pageId?'/pages/'+source.pageId:'')+'#block-'+source.id};
      }else p.synced=undefined;
      if (!b.synced || (applied?.operation.action === 'editSynced' && applied.source === p))
        p.syncDraft = undefined;
      p.cells = b.cells;
      p.language = b.language;
      p.attachment = b.attachment;
      p.image = b.image;
      p.media = b.media;
      p.checked = b.checked;
      p.row.dataset.checked = String(b.checked);
      p.nest(b.parentId, b.parentId ? (paragraphs.get(b.parentId)?.depth ?? 0) + 1 : 0);
      paragraphs.set(b.blockId, p);
      const expected = editor.children.item(cursor++);
      if (expected !== p.row) editor.insertBefore(p.row, expected);
      if (p === draft) cursor += queued.filter((item) => item.draft).length;
      p.view.dom.setAttribute(
        'aria-label',
        document.documentElement.lang === 'en'
          ? `Block ${i + 1}, level ${p.depth + 1}`
          : `블록 ${i + 1}, ${p.depth + 1}단계`,
      );
    }
    const active =
      applied?.operation.action === 'moveIntoPanel'
        ? applied.operation.panel
        : applied?.receipt?.createdBlockId;
    content.render(canEdit, active ?? undefined);
    if (applied?.operation.action==='linkSynced'||applied?.operation.action==='detachSynced') {
      applied.source.view.setProps({editable:()=>canEdit});
      applied.source.focus(0);
    }
    if (applied?.operation.action === 'afterLayout' && active) paragraphs.get(active)?.focus(0);
    if (applied?.operation.action === 'wrapColumns' || applied?.operation.action === 'wrapTabs')
      applied.source.focus(applied.source.text.length);
    if (applied?.operation.action === 'indent' && applied.source.row.hidden)
      content.reveal(applied.source);
    if (
      !undoAfterSave &&
      applied &&
      (applied.operation.action === 'setBookmark' ||
        applied.operation.action === 'setSource' ||
        applied.operation.action === 'setTable' ||
        applied.operation.action === 'mention' ||
        applied.operation.action === 'split' ||
        (applied.operation.action === 'convert' && isEmptyBlock(applied.operation.kind))) &&
      keep.has(applied.source.id)
    )
      applied.source.view.setProps({ editable: () => true });
    if (
      applied?.operation.action === 'setImage' ||
      applied?.operation.action === 'setMediaDescription'
    ) {
      descriptions.close();
      if (!undoAfterSave && keep.has(applied.source.id) && !applied.source.row.hidden)
        applied.source.row.querySelector<HTMLButtonElement>('.image-tools button')?.focus();
    } else if (
      applied?.operation.action === 'setBookmark' ||
      applied?.operation.action === 'setTable' ||
      applied?.operation.action === 'setSource'
    ) {
      bookmarks.close();
      sources.close();
      tables.close();
      if (!undoAfterSave && keep.has(applied.source.id) && !applied.source.row.hidden)
        applied.source.focus(0);
    } else if (deletedIndex >= 0) {
      const neighbor = ordered()[Math.min(paragraphs.size - 1, Math.max(0, deletedIndex - 1))];
      if (neighbor?.row.hidden) content.reveal(neighbor);
      neighbor?.focus(neighbor.text.length);
    } else if (
      applied?.operation.action === 'mention' &&
      !undoAfterSave &&
      keep.has(applied.source.id)
    ) {
      const { start, label } = applied.operation;
      if (!applied.source.row.hidden)
        applied.source.focus(Math.min(start + label.length, applied.source.text.length));
    } else if (applied?.operation.action === 'convert' && keep.has(applied.source.id)) {
      const p = applied.source;
      if (p.leaf || !p.view.hasFocus()) p.focus(p.text.length);
    } else if (focus && keep.has(focus.id) && !focus.view.hasFocus() && !focus.row.hidden)
      focus.view.focus();
    if (draft?.leaf) draft.focus(0);
  }
  let scheduleId: number, reconnectId: number, accessRetry: number;
  let retry = 300;

  function deny() {
    window.clearTimeout(expiryTimer);
    if (stopped) return;
    stopped = true;
    document.body.classList.remove('doc-checking-row');
    const selection = window.getSelection();
    if (selection?.anchorNode && editor.contains(selection.anchorNode)) selection.removeAllRanges();
    abort.abort();
    clearPresence();
    socket?.close();
    window.clearTimeout(scheduleId);
    window.clearTimeout(reconnectId);
    window.clearTimeout(reconnectRetry);
    window.clearTimeout(accessRetry);
    tools.close();
    for (const draft of drafts()) draft.destroy();
    queued.length = 0;
    task = undefined;
    for (const p of paragraphs.values()) p.destroy();
    paragraphs.clear();
    pending = undefined;
    editor.replaceChildren();
    report('연결 종료');
  }

  // 쓰기·조합·충돌 중에도 이전 행과 열을 먼저 가린 뒤 허용된 초안만 다시 표시한다.
  let columnSeq = 0;
  let rowSeq = 0;
  function protectAccess(update: Pick<Snapshot, 'columnSeq' | 'rowSeq'>) {
    const rowChanged = (update.rowSeq ?? 0) > rowSeq;
    if (!rowChanged && (update.columnSeq ?? 0) <= columnSeq) return false;
    cursors?.clear();
    columnSeq = Math.max(columnSeq, update.columnSeq ?? 0);
    rowSeq = Math.max(rowSeq, update.rowSeq ?? 0);
    if (head < 0 || Math.max(columnSeq, rowSeq) <= head) return false;
    if (rowChanged && pages) {
      document.body.classList.add('doc-checking-row');
      window.getSelection()?.removeAllRanges();
    }
    pages?.redact(columnSeq, rowSeq);
    return true;
  }

  async function read(after: number, signal = abort.signal) {
    const session = await getSession(signal);
    signal.throwIfAborted();
    if (!session || (sessionId && session.sessionId !== sessionId))
      throw new ApiError(401, 'SESSION_CHANGED');
    sessionId = session.sessionId;
    const snapshot = await get<Snapshot>(
      path +
        (pageId
          ? '?pageId=' + encodeURIComponent(pageId) + (after < 0 ? '' : '&afterSeq=' + after)
          : after < 0
            ? ''
            : '?afterSeq=' + after),
      signal,
    );
    signal.throwIfAborted();
    if (head >= 0 && (snapshot.canManagePages ?? snapshot.canEdit) !== canManagePages)
      throw new ApiError(403, 'ACCESS_CHANGED');
    if (!stopped) {
      protectAccess(snapshot);
      const required = Math.max(rowSeq, columnSeq);
      if (snapshot.headSeq < required) throw new Error('이전 권한의 조회 응답');
      if (head >= 0 && required > head) {
        if (canEdit && snapshot.pages?.some((p) => p.id === pageId && p.rowReadOnly)) {
          deny();
          pages?.reopen();
        } else {
          pages?.redact(columnSeq, rowSeq, snapshot);
        }
      }
    }
    return snapshot;
  }

  function schedule(delay = 110) {
    if (stopped || conflict) return;
    clearTimeout(scheduleId);
    scheduleId = window.setTimeout(sync, delay);
  }

  function fatal(error: unknown) {
    return (
      error instanceof ApiError &&
      ([401, 403, 404].includes(error.status) || error.code === 'SESSION_CHANGED')
    );
  }

  function hold() {
    conflict = true;
    bookmarks.reject();
    descriptions.reject();
    tables.reject();
    sources.reject();
    mentions.close();
    formatting.close();
    publishHistory();
    tools.close();
    for (const draft of drafts()) draft.view.setProps({ editable: () => false });
    report('저장 보류');

    for (const p of paragraphs.values()) p.view.setProps({ editable: () => false });
  }

  // 저장 거절 후 재조회와 조합이 끝나면 입력을 잠그고, 응답 대기 중 덧붙인 글자까지 보존한다.
  async function saveConflict(op: Pending) {
    if (!pages || !op.paragraph.dirty) return;
    const p = op.paragraph;
    const original = JSON.parse(op.payload);
    const body = JSON.stringify({
      change: original,
      ...(p.text !== op.after && { draft: p.text }),
      baseText: p.base,
    });
    pages.conflict('saving');
    for (let attempt = 0; attempt < 2; attempt++) {
      try {
        const response = await change(sessionId, path + '/conflict-copies', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          signal: AbortSignal.any([abort.signal, AbortSignal.timeout(8000)]),
          body,
        });
        const copy: ConflictCopy = await response.json();
        if (!stopped) pages.conflict(copy);
        return;
      } catch (error) {
        if (stopped) return;
        if (fatal(error)) return deny();
        if (error instanceof ApiError && error.status < 500) break;
        // 사본 승인 응답이 유실된 경우 같은 변경 ID와 입력으로만 다시 요청한다.
      }
    }
    pages.conflict(undefined);
  }

  function movingOrDeleting() {
    const op = task?.operation;
    return (
      op?.action==='linkSynced'||op?.action==='editSynced'||op?.action==='detachSynced'||
      layoutAction(op) ||
      op?.action === 'move' ||
      op?.action === 'delete' ||
      (op?.action === 'batch' && op.command !== 'duplicate')
    );
  }

  function cancelBlockEdit() {
    // 화면에서 선택한 위치를 새 구조에 그대로 적용하거나 이동된 블록을 지우지 않는다.
    task = undefined;
    undoAfterSave = false;
    superseded = 'block';
    refresh = true;
    pauseHistory();
  }

  // 한 번에 한 요청만 보낸다. 응답을 받지 못한 경우 같은 ID와 본문을 재전송한다.
  async function sync() {
    if (stopped || conflict || busy) return;
    const blocks = [...paragraphs.values()];
    if (drafts().some((d) => d.composing) || blocks.some((p) => p.composing)) {
      schedule();
      return;
    }
    busy = true;
    let delay = 100;
    try {
      // 붙여넣기와 마크다운 변환 직전의 원문을 먼저 승인받고 이후 입력은 다음 저장으로 분리한다.
      const staged = task?.beforeText !== undefined ? task : undefined;
      const local = staged?.source ?? blocks.find((p) => p.dirty);
      if (!refresh && !pending && local && !task?.payload && local.base !== staged?.beforeText) {
        const after = staged?.beforeText ?? local.text;
        pending = {
          paragraph: local,
          after,
          payload: JSON.stringify({
            changeId: crypto.randomUUID(),
            ...(pageId ? { pageId } : {}),
            blockId: local.id,
            baseSeq: local.seq,
            ...local.localDifference(after),
          }),
        };
      }
      const op = pending;
      if (op && !op.approved && !op.rejected) {
        report('저장 중');
        const response = await change(sessionId, path + '/changes', {
          method: 'POST',
          signal: abort.signal,
          headers: { 'Content-Type': 'application/json' },
          body: op.payload,
        });
        op.approved = (await response.json()).seq;
      }
      const edit = !op ? task : undefined;
      if (edit && !edit.receipt) {
        if (!edit.payload) {
          if (
            (edit.operation.action === 'convert' &&
              isEmptyBlock(edit.operation.kind) &&
              !!edit.source.text) ||
            (edit.formatting &&
              [...edit.formatting].some(
                ([p, text]) => p.text !== text || !p.row.isConnected || p.leaf,
              )) ||
            (edit.deleting && [...edit.deleting].some(([p, text]) => p.text !== text)) ||
            ((edit.operation.action === 'split' ||
              edit.operation.action === 'format' ||
              edit.operation.action === 'setBookmark' ||
              edit.operation.action === 'setSource' ||
              edit.operation.action === 'setTable' ||
              edit.operation.action === 'mention' ||
              edit.operation.action === 'delete') &&
              edit.source.text !== edit.sourceText)
          ) {
            hold();
            return;
          }
          edit.payload =
            edit.operation.action === 'attach' || edit.operation.action === 'uploadCell'
              ? new URLSearchParams({
                  ...(edit.operation.action === 'uploadCell' && {
                    sourceId: edit.operation.sourceId,
                    rowId: edit.operation.rowId,
                    propertyId: edit.operation.propertyId,
                    ...(edit.operation.inline && { inline: 'true' }),
                    ...(edit.operation.linked && { linked: 'true' }),
                  }),
                  changeId: crypto.randomUUID(),
                  ...(pageId ? { pageId } : {}),
                  blockId: edit.source.id,
                  baseSeq: String(head),
                }).toString()
              : JSON.stringify({
                  changeId: crypto.randomUUID(),
                  ...(pageId ? { pageId } : {}),
                  blockId: edit.history?.blockId ?? edit.source.id,
                  baseSeq: head,
                  operation: edit.operation,
                });
        }
        const response =
          edit.operation.action === 'attach' || edit.operation.action === 'uploadCell'
            ? await upload(sessionId, path, edit.payload, edit.operation, abort.signal)
            : await change(sessionId, path + '/blocks', {
                method: 'POST',
                signal: abort.signal,
                headers: { 'Content-Type': 'application/json' },
                body: edit.payload,
              });
        edit.receipt = await response.json();
        if (edit.operation.action === 'attach') attachments.clear();
      }
      if (op || edit || head < target || refresh || checkExpiry || reviewVersion !== reviewed) {
        const version = reviewVersion;
        const snapshot = await read(head);
        if (version !== reviewVersion) return;
        // 원본이 잠기거나 회수된 뒤 늦게 도착한 예전 조회 결과를 다시 표시하지 않는다.
        if (snapshot.headSeq < target && snapshot.blocks.some((b) => b.synced)) return;
        if (stopped || drafts().some((d) => d.composing) || blocks.some((p) => p.composing)) return;
        if (
          edit &&
          (!snapshot.fullSnapshot || !edit.receipt || snapshot.headSeq < edit.receipt.seq)
        )
          return;
        if (op?.rejected) {
          // 삭제·종류 변경으로 원문을 숨길 수 있는 구조 변경은 보류 화면에 적용하지 않는다.
          if (!snapshot.fullSnapshot && !task) {
            for (const block of snapshot.blocks) {
              const p = paragraphs.get(block.blockId);
              if (p && p !== op.paragraph && !p.dirty) {
                p.replace(block.text, snapshot.headSeq);
                p.applyMarks(block.marks ?? []);
              }
            }
            content.refreshToc();
          }
          hold();
          if (!task && snapshot.canEdit && snapshot.blocks.some(
            (b) => b.blockId === op.paragraph.id && b.kind === 'paragraph',
          )) void saveConflict(op);
          return;
        }
        if (op && (!op.approved || snapshot.headSeq < op.approved)) return;
        // 대기하던 명령은 자신의 본문 저장만 추가된 경우에만 새 순번을 사용한다.
        if (
          op &&
          movingOrDeleting() &&
          (op.approved !== head + 1 || snapshot.headSeq !== op.approved || snapshot.fullSnapshot)
        )
          cancelBlockEdit();
        if (!edit && task && snapshot.fullSnapshot) {
          hold();
          return;
        }
        const updates = new Map(snapshot.blocks.map((b) => [b.blockId, b]));
        if (snapshot.fullSnapshot && blocks.some((p) => p.dirty && !updates.has(p.id))) {
          hold();
          return;
        }
        for (const p of blocks) {
          const incoming = updates.get(p.id);
          const remote = incoming?.text;
          // 원격에서 빈 블록을 목차나 구분선, 표로 바꿔도 전송 대기 중인 입력은 숨기지 않는다.
          if (
            (incoming?.kind==='synced' || isEmptyBlock(incoming?.kind) ||
              incoming?.kind === 'table' ||
              isSource(incoming?.kind)) &&
            p.dirty &&
            (op?.paragraph !== p || p.text !== op.after)
          ) {
            hold();
            return;
          }
          if (task?.beforeText !== undefined && task.source === p) {
            // 원문 승인과 명령 승인 사이에 먼저 표시한 변경을 되돌리지 않는다.
            if (op?.paragraph === p) {
              if (remote !== op.after) {
                hold();
                return;
              }
              p.base = remote;
              p.seq = snapshot.headSeq;
              pending = undefined;
              continue;
            }
            if (edit === task) {
              if (remote !== edit.sourceText && p.text !== edit.sourceText) {
                hold();
                return;
              }
              p.base = edit.sourceText;
              p.seq = snapshot.headSeq;
            } else if (remote !== undefined && remote !== p.base) {
              hold();
              return;
            }
          }
          if (op?.paragraph === p) {
            if (remote === undefined) {
              hold();
              return;
            }
            // 전송 중 추가로 입력한 글자는 그대로 두고 다음 저장의 기준만 갱신한다.
            if (p.text !== op.after) {
              if (remote !== op.after) {
                hold();
                return;
              }
              p.base = remote;
              p.seq = snapshot.headSeq;
            } else p.replace(remote, snapshot.headSeq);
            pending = undefined;
          } else if (!p.dirty) {
            p.replace(remote ?? p.base, snapshot.headSeq);
          }
          if (!snapshot.fullSnapshot && incoming && !p.dirty) p.applyMarks(incoming.marks ?? []);
        }
        if (snapshot.canEdit !== canEdit) {
          // 문서 권한은 유지된다. 새 편집 모드에서만 필요한 이벤트와 도구를 다시 연결한다.
          if (!snapshot.fullSnapshot || drafts().length || blocks.some((p) => p.dirty)) {
            hold();
            return;
          }
          canEdit = snapshot.canEdit;
          lastControls = undefined;
          for (const p of paragraphs.values()) p.destroy();
          paragraphs.clear();
        }
        if (snapshot.fullSnapshot) rebuild(snapshot, edit);
        else content.refreshToc();
        if (conflict) return;
        if (edit) task = queued.shift();
        head = snapshot.headSeq;
        publishPages(snapshot);
        reviewed = version;
        edit?.done?.();
        history = { undo: snapshot.undo, redo: snapshot.redo };
        const replaced = edit?.operation.action === 'replace';
        if (edit?.history || refresh || (replaced && !undoAfterSave))
          resumeHistory(edit?.history?.blockId);
        publishView(replaced ? 'done' : rejected);
        rejected = undefined;
        refresh = false;
        if (undoAfterSave && !pending && !task && !ordered().some((p) => p.dirty)) {
          undoAfterSave = false;
          const approved = op?.approved ?? edit?.receipt?.seq;
          if (approved && approved === head && history.undo?.seq === approved) {
            beginHistory('undo', history.undo);
          } else {
            superseded = approved !== head ? 'history' : undefined;
            resumeHistory();
          }
        }
      }
      report(
        task || ordered().some((p) => p.dirty)
          ? '저장 중'
          : socket?.readyState !== WebSocket.OPEN
            ? '재연결 중'
            : canEdit
              ? '저장됨'
              : '보기 전용',
      );
      retry = 300;
    } catch (error) {
      if (stopped) return;
      // 원본의 구조 권한만 바뀐 경우에는 문서를 닫지 않고 초안을 유지한다.
      const restricted =
        error instanceof ApiError &&
        ['DATABASE_STRUCTURE_FORBIDDEN', 'COLUMN_EDIT_FORBIDDEN', 'ROW_EDIT_FORBIDDEN'].includes(error.code);
      if (error instanceof ApiError && error.code === 'ROW_EDIT_FORBIDDEN' && pageId &&
          task?.operation.action !== 'database' && task?.operation.action !== 'uploadCell' && task?.operation.action !== 'movePage') {
        deny();
        pages?.reopen();
      } else if (fatal(error) && !restricted) deny();
      else if (
        error instanceof ApiError &&
        error.status === 409 &&
        error.code === 'DOC_RESYNC_REQUIRED' &&
        pending &&
        !pending.approved &&
        !pending.rejected
      ) {
        // 원문과 최초 범위를 유지한 채 조회만 재시도한다.
        pending.rejected = true;
        pauseHistory();
        refresh = true;
        delay = 0;
      } else if (
        error instanceof ApiError &&
        ((error.status===409 && (error.code==='DOC_RESYNC_REQUIRED' || error.code==='PAGE_NOT_EDITABLE'))||
          (error.status===422 && error.code==='INVALID_SYNCED_BLOCK')) &&
        movingOrDeleting() &&
        task?.payload &&
        !task.receipt &&
        !pending
      ) {
        cancelBlockEdit();
        delay = 0;
      } else if (
        error instanceof ApiError &&
        task?.done &&
        (task.operation.action === 'paste' || task.operation.action === 'setTable') &&
        [400, 409, 413, 422].includes(error.status) &&
        task.payload &&
        !task.receipt &&
        !pending
      ) {
        if (error.status === 409) superseded = 'block';
        task.done(error.code);
        task = undefined;
        undoAfterSave = false;
        refresh = true;
        delay = 0;
      } else if (
        error instanceof ApiError &&
        (restricted || error.status === 409 || error.status === 422 ||
          (task?.operation.action === 'uploadCell' && [400, 413, 500].includes(error.status))) &&
        task &&
        [
          'createPage',
          'database',
          'uploadCell',
          'createDatabase',
          'createRow',
          'duplicatePage',
          'renamePage',
          'movePage',
          'setPageState',
          'setPageStyle',
          'setWiki',
          'assignWiki',
          'verifyWiki',
          'cancelWikiVerification',
        ].includes(task.operation.action) &&
        task.payload &&
        !task.receipt &&
        !pending
      ) {
        if (task.done) task.done(error.code);
        else pages?.warn('conflict');
        task = undefined;
        undoAfterSave = false;
        refresh = true;
        delay = 0;
      } else if (
        error instanceof ApiError &&
        (error.status === 409 || error.status === 422) &&
        task?.operation.action === 'replace' &&
        task.payload &&
        !pending &&
        !task.receipt
      ) {
        // 오래된 검색 결과로 다시 실행하지 않고 새 스냅샷에서 찾도록 한다.
        rejected = error.status === 409 ? 'stale' : 'invalid';
        task = undefined;
        undoAfterSave = false;
        refresh = true;
        delay = 0;
      } else if (
        task?.operation.action === 'attach' &&
        task.payload &&
        !task.receipt &&
        !pending &&
        (task.operation.controller.signal.aborted ||
          (error instanceof ApiError && error.status < 500))
      ) {
        attachments.reject(
          task.source,
          task.operation.controller.signal.aborted,
          error instanceof ApiError && error.status === 409,
        );
        task = undefined;
        undoAfterSave = false;
        resumeHistory();
        refresh = true;
        delay = 0;
      } else if (
        error instanceof ApiError &&
        [409, 422].includes(error.status) &&
        (task?.operation.action === 'setBookmark' ||
          task?.operation.action === 'setImage' ||
          task?.operation.action === 'setMediaDescription' ||
          task?.operation.action === 'setTable' ||
          task?.operation.action === 'setSource') &&
        !task.receipt &&
        task.payload &&
        !pending
      ) {
        task = undefined;
        resumeHistory();
        bookmarks.reject();
        descriptions.reject();
        tables.reject();
        sources.reject();
        refresh = true;
        delay = 0;
      } else if (
        error instanceof ApiError &&
        error.status === 422 &&
        task?.operation.action === 'mention' &&
        !task.receipt &&
        task.payload &&
        !pending
      ) {
        const source = task.source;
        task = undefined;
        undoAfterSave = false;
        resumeHistory();
        report('저장됨');
        mentions.open(
          source,
          document.documentElement.lang === 'en'
            ? 'Check the date or select the page again.'
            : '날짜를 확인하거나 페이지를 다시 선택해 주세요.',
        );
      } else if (
        error instanceof ApiError &&
        error.status === 409 &&
        task?.history &&
        !task.receipt
      ) {
        // 다른 탭의 후속 변경을 대상으로 실행 취소를 자동 재시도하지 않는다.
        superseded = 'history';
        task = undefined;
        refresh = true;
        report('재연결 중');
        delay = 0;
      } else if (error instanceof ApiError && error.status < 500) hold();
      else {
        report('재연결 중');
        delay = retry;
        retry = Math.min(5000, retry * 2);
      }
    } finally {
      busy = false;
      formatting.refresh();
      cursors?.refresh();
      publishHistory();
      if (
        !stopped &&
        (refresh || checkExpiry || reviewVersion !== reviewed || task || pending || head < target || ordered().some((p) => p.dirty))
      )
        schedule(delay);
    }
  }

  // 편집 요청이 대기 중이거나 충돌로 멈춘 경우에도 권한 확인은 독립적으로 재시도한다.
  async function verifyAccess(seq: number) {
    if (stopped || seq <= head || seq < Math.max(rowSeq, columnSeq)) return;
    try {
      await read(head);
    } catch (error) {
      if (stopped) return;
      if (fatal(error)) deny();
      else if (seq === Math.max(rowSeq, columnSeq))
        accessRetry = window.setTimeout(() => void verifyAccess(seq), 800);
    }
  }

  function redactSynced(){
    for(const row of ordered())if(row.row.dataset.kind==='synced'){
      row.row.querySelector('.doc-synced')?.remove();
      row.replace('',head);
      row.synced=undefined;
    }
  }
  let reconnectCheck: AbortController | undefined;
  let reconnectRetry: number | undefined;
  // 조합·저장 대기·충돌 중에는 sync가 멈춰도 이 기기의 세션과 편집 권한을 확인한다.
  async function checkReconnect() {
    if (stopped) return;
    window.clearTimeout(reconnectRetry);
    reconnectCheck?.abort();
    const check = new AbortController();
    reconnectCheck = check;
    const signal = AbortSignal.any([abort.signal, check.signal, AbortSignal.timeout(8000)]);
    try {
      const snapshot = await read(head, signal);
      if (signal.aborted) return;
      target = Math.max(target, snapshot.headSeq);
      schedule();
    } catch (error) {
      if (stopped || check.signal.aborted) return;
      if (fatal(error)) deny();
      else reconnectRetry = window.setTimeout(checkReconnect, 800);
    } finally {
      if (reconnectCheck === check) reconnectCheck = undefined;
    }
  }

  function join(ws: WebSocket) {
    if (!pages || stopped || ws !== socket || head < 0) return;
    ws.send(JSON.stringify({ type: 'presence', pageId: pageId ?? null, cursors: true }));
    cursors?.open(ws);
  }

  function connect(reconnecting = false) {
    if (stopped) return;
    const url = new URL('/api/v1' + path + '/live', location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(url);
    socket = ws;
    let received = false;
    ws.onopen = () => join(ws);
    let lastPresence: string | undefined;
    ws.onmessage = (event) => {
      if (stopped || ws !== socket) return;
      const update = JSON.parse(event.data);
      if (Array.isArray(update.cursors)) {
        cursors?.receive(update);
        return;
      }
      // 명단은 본문 순번·검토 권한 재조회에 영향을 주지 않는다.
      if (Array.isArray(update.presence)) {
        if (!update.presence.length) cursors?.clear();
        if (lastPresence !== event.data) pages?.presence(update.presence);
        lastPresence = event.data;
        window.clearTimeout(presenceTimer);
        presenceTimer = window.setTimeout(() => {
          if (stopped || socket !== ws) return;
          clearPresence();
          ws.close();
        }, 15000);
        return;
      }
      // 페이지 전환 중에도 트리가 남아 있으므로 행·열 권한 변경을 즉시 반영한다.
      if (head < 0) {
        if (Math.max(update.rowSeq ?? 0, update.columnSeq ?? 0) > (pages?.previousSeq ?? 0)) {
          deny();
          return;
        }
        target = Math.max(target, update.headSeq);
        return;
      }
      // 같은 순번으로 재접속해도 세션이 바뀔 수 있다. 끊길 때 시작한 조회를 새 조회로 교체한다.
      if (reconnecting && !received) void checkReconnect();
      // 미승인 쓰기를 기다리는 동안에도 현재 권한을 별도로 확인한다.
      if (protectAccess(update)) {
        for (const p of ordered()) p.syncDraft = undefined;
        window.clearTimeout(accessRetry);
        void verifyAccess(Math.max(rowSeq, columnSeq));
      }
      const seq = update.headSeq;
      // 같은 순번이 다시 오면 본문 조회가 끝나기 전이라도 앞선 권한 응답을 폐기한다.
      if (!canManagePages && seq === target) {
        reviewVersion++;
        if (received) pages?.clearReview();
      }
      received = true;
      if (seq > head) {
        imports.invalidate();
        cursors?.clear();
        redactSynced();
      }
      target = Math.max(target, seq);
      onRemote?.(target);
      if (!conflict) schedule();
    };
    ws.onclose = () => {
      if (stopped || ws !== socket) return;
      if (head < 0) return deny();
      imports.invalidate();
      clearPresence();
      onRemote?.(undefined);
      redactSynced();
      checkExpiry = true;
      if (!conflict) report('재연결 중');
      reconnectId = window.setTimeout(() => connect(true), 800);
      // 연결이 계속 실패해도 진행 중인 권한 조회는 중단하지 않는다.
      if (!reconnectCheck) void checkReconnect();
    };
  }

  async function start() {
    try {
      // 전환 중 응답이 지연돼도 원문 공유 회수를 감시한다. 세션이 바뀌면 응답을 버린다.
      if (pages?.previousSeq !== undefined) connect();
      const signal = socket ? AbortSignal.any([abort.signal, AbortSignal.timeout(15000)]) : abort.signal;
      const doc = await read(-1, signal);
      if (socket) {
        const check = await get<{ sessionId: string }>(path + '/outline?check=true', signal);
        if (check.sessionId !== sessionId) return deny();
      }
      if (stopped) return;
      onOpen(doc);
      head = doc.headSeq;
      target = Math.max(target, head);
      canManagePages = doc.canManagePages ?? doc.canEdit;
      canEdit = doc.canEdit;
      rebuild(doc);
      const anchor=ordered().find(p=>'#'+p.row.id===location.hash);
      if(anchor){
        content.reveal(anchor);
        anchor.row.scrollIntoView({block:'center'});
        if(canEdit)anchor.focus(0);
      }
      publishPages(doc);
      publishView();
      history = { undo: doc.undo, redo: doc.redo };
      publishHistory();
      if (!socket) connect();
      else if (socket.readyState === WebSocket.OPEN) {
        join(socket);
        onRemote?.(target);
        schedule();
      }
    } catch {
      deny();
    }
  }
  function publishPages(snapshot: Snapshot) {
    if (snapshot.headSeq < Math.max(columnSeq, rowSeq)) return;
    cursors?.snapshot(snapshot);
    // 서버가 계산한 남은 시간으로 재조회한다. 기기의 날짜나 표준시로 검증을 판정하지 않는다.
    window.clearTimeout(expiryTimer);
    checkExpiry = false;
    // 회원 정지·공유 회수는 문서 순번을 바꾸지 않는다.
    watchingWiki = Boolean(snapshot.wiki);
    let next = watchingWiki ? 15_000 : Infinity;
    for (const item of snapshot.wiki?.assignments ?? [])
      if (item.remainingMs) next = Math.min(next, item.remainingMs);
    for (const page of snapshot.pages ?? []) {
      for (const item of Object.values(page.verifications ?? {}))
        if (item.remainingMs) next = Math.min(next, item.remainingMs);
      for (const t of page.rowTemplates ?? [])
        next = Math.min(next, t.repeat?.refreshMs ?? Infinity);
    }
    if (Number.isFinite(next)) {
      expiryTimer = window.setTimeout(() => {
        checkExpiry = true;
        schedule(0);
      }, Math.min(next, 2_147_483_647));
    }
    pages?.update({
      input,
      pageStyle: snapshot.pageStyle,
      wiki: snapshot.wiki,
      sessionId,
      rowSeq,
      columnSeq,
      isOwner: snapshot.isOwner,
      canComment: snapshot.canComment,
      canSuggest: snapshot.canSuggest,
      canManagePages,
      pageState: snapshot.pageState ?? 'active',
      canLeave: () => viewReady(snapshot.headSeq),
      unsaved: () => Boolean(unsaved()),
      inactivePages: snapshot.inactivePages ?? [],
      pages: snapshot.pages ?? [],
      canEdit,
      headSeq: head,
      assignees: async (rowId, propertyId, name, signal, sourcePage = pageId) => {
        const response = await change(sessionId, path + '/pages/' + sourcePage + '/assignees', {
          method: 'POST', signal, headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ rowId, propertyId, name }),
        });
        return response.json();
      },
      run: (operation, done) => {
        const first = ordered()[0];
        return Boolean(
          first && viewReady(snapshot.headSeq) && issue(first, operation, undefined, done),
        );
      },
    });
  }
  function unsaved() {
    return (
      !stopped &&
      (bookmarks.dirty() ||
        sources.dirty() ||
        tables.dirty() ||
        descriptions.dirty() ||
        dirtyTitle?.() ||
        task ||
        pending ||
        [...paragraphs.values()].some((p) => p.dirty || p.composing))
    );
  }
  function unload(e: BeforeUnloadEvent) {
    if (unsaved()) e.preventDefault();
  }
  function leave(e: MouseEvent) {
    if (
      !e.metaKey &&
      !e.ctrlKey &&
      e.target instanceof Element &&
      e.target.closest('a[href]') &&
      !e.target.closest('.doc-conflict a[target="_blank"]') &&
      unsaved()
    ) {
      if (e.target.closest('[data-page-link]')) {
        e.preventDefault();
        e.stopPropagation();
        pages?.warn('pending');
        return;
      }
      if (
        !window.confirm(
          document.documentElement.lang === 'en'
            ? 'Leave without saving your changes?'
            : '저장되지 않은 변경 사항을 두고 이동할까요?',
        )
      ) {
        e.preventDefault();
        e.stopPropagation();
      }
    }
  }
  window.addEventListener('beforeunload', unload);
  window.addEventListener('pagehide', deny);
  document.addEventListener('click', leave, true);
  void start();
  return () => {
    window.removeEventListener('beforeunload', unload);
    window.removeEventListener('pagehide', deny);
    document.removeEventListener('click', leave, true);
    deny();
  };
}
