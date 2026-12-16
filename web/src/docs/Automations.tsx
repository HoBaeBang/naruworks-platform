import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowDown, CircleCheck, CirclePause, CircleX, Plus } from 'lucide-react';
import { Modal } from '../Common';
import { ActionEditor } from './PropertyAction';
import type { AutomationDraft, DatabaseChange } from './commands';
import type { Page, PageControls } from './editor';
import './automations.css';

const watchable = new Set(['text', 'number', 'checkbox', 'select', 'status', 'multiSelect', 'date', 'dateRange',
  'url', 'phone', 'email', 'assignee', 'location', 'place']);
const clock = (minute: number) => [Math.floor(minute / 60), minute % 60].map(n => String(n).padStart(2, '0')).join(':');
const blank: AutomationDraft = { name: '', fieldId: '', argument: '' };

type Props = { source: Page; view: PageControls; ready: boolean; seq: number; close: () => void };
export default function Automations({ source, view, ready, seq, close }: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const rules = source.automations ?? [];
  const [selected, choose] = useState(rules[0]?.id);
  const [draft, edit] = useState<AutomationDraft | undefined>(rules.length ? undefined : blank);
  const [time, setTime] = useState('09:00');
  const [removing, confirm] = useState(false);
  const [saving, pending] = useState(false);
  const [error, fail] = useState(false);
  const title = label('자동화', 'Automations');
  const rule = rules.find(r => r.id === selected);
  if (view.headSeq !== seq || (!rule && !draft)) return createPortal(<Modal title={title} close={close}>
    <p role="alert">{label('문서가 변경되었습니다. 창을 다시 열어 주세요.', 'The document changed. Reopen to review.')}</p>
  </Modal>, document.body);

  const properties = source.properties ?? [];
  const dates = properties.filter(p => p.kind === 'date');
  const templates = source.rowTemplates ?? [];
  const template = templates.find(t => t.id === (draft ? draft.templateId : rule?.templateId));
  const scheduled = draft?.dueMinute !== undefined;
  const canManage = view.isOwner || rule?.mine;
  const blocked = saving || !ready;
  const field = properties.find(p => p.id === rule?.fieldId);
  const watch = properties.find(p => p.id === rule?.watchId);
  const display = field?.kind === 'checkbox'
    ? rule?.argument === 'true' ? label('선택됨', 'Checked') : label('해제됨', 'Unchecked')
    : field?.options?.find(o => o.id === rule?.argument)?.name ?? rule?.argument;
  const submit = (change: DatabaseChange) => {
    if (blocked || !source.sourceId) return;
    pending(true);
    fail(false);
    if (!view.run({ action: 'database', sourceId: source.sourceId, change }, code => {
      pending(false);
      if (code) fail(true);
      else close();
    })) {
      pending(false);
      fail(true);
    }
  };
  function change(transition: 'pause' | 'resume' | 'retry' | 'remove', attemptSeq?: number) {
    if (rule) submit({ action: 'changeAutomation', ruleId: rule.id, transition, attemptSeq });
  }
  const added = label('행 추가', 'Row added');
  const due = label('날짜 도래', 'Date reached');
  const create = label('템플릿으로 새 행 만들기', 'Create row from template');
  const notify = label('내부 알림', 'Internal notification');
  const creator = label('규칙 저장자', 'Rule creator');
  const assignees = properties.filter(p => p.kind === 'assignee');
  const updateRow = label('같은 행 수정', 'Update this row');
  const changed = label('속성 변경', 'Property changed');
  return createPortal(<Modal title={title} close={() => { if (!saving) close(); }}>
    <div className="page-form db-form db-automation">
      <strong>{source.title}</strong>
      {draft ? <form onSubmit={event => {
        event.preventDefault();
        const [hours, minutes] = time.split(':').map(Number);
        if (scheduled && !time) return;
        submit({ action: 'saveAutomation', ruleId: selected || undefined, ...draft,
          dueMinute: scheduled ? hours * 60 + minutes : undefined });
      }}>
        <label>{label('규칙 이름', 'Rule name')}
          <input required maxLength={80} value={draft.name} disabled={saving}
            onChange={e => edit({ ...draft, name: e.target.value })} /></label>
        <fieldset disabled={saving}>
          <legend>{label('실행 조건', 'Trigger')}</legend>
          <label>{label('실행 시점', 'When')}
            <select value={(scheduled ? 'due-' : '') + (draft.watchId ?? '')} onChange={e => {
              const byDate = e.target.value.startsWith('due-');
              const watchId = e.target.value.replace(/^due-/, '') || undefined;
              edit({ ...draft, watchId, dueMinute: byDate ? 540 : undefined,
                ...(!watchId && draft.notify ? { notify: 'creator' as const, assigneeId: undefined } : {}),
                templateId: byDate ? undefined : draft.templateId,
                ...(watchId === draft.fieldId ? { fieldId: '', argument: '' } : {}) });
            }}>
              <option value="">{added}</option>
              <optgroup label={changed}>
                {properties.filter(p => watchable.has(p.kind)).map(p =>
                  <option key={p.id} value={p.id}>{p.name} · {changed}</option>)}
              </optgroup>
              {dates.length > 0 && <optgroup label={due}>
                {dates.map(p => <option key={p.id} value={'due-' + p.id}>{p.name} · {due}</option>)}
              </optgroup>}
            </select>
          </label>
          {scheduled && <label>{label('실행 시각 · 한국 시간', 'Run time · KST')}
            <input type="time" required value={time} onChange={e => setTime(e.target.value)} /></label>}
          <small>{scheduled ? label('저장·재개한 날부터 날짜별로 한 행에 한 번 실행합니다. 오늘 시각이 지났다면 곧 실행합니다.',
            'Runs once per row and date from the day you save or resume. Past times today run shortly.') : draft.watchId ? label('직접 편집하거나 버튼으로 값을 바꾸거나 지울 때 실행합니다.',
            'Runs when a direct edit or button changes or clears the value.')
            : label('직접 추가, 버튼, 폼 제출, 행 템플릿과 반복 예약을 포함합니다.',
              'Includes manual additions, buttons, forms, templates and repeats.')}</small>
        </fieldset>
        <ArrowDown size={18} aria-hidden />
        <fieldset disabled={saving}>
          <legend>{label('실행 동작', 'Action')}</legend>
          <label>{label('작업 선택', 'Choose action')}
            <select value={draft.notify ? 'notify' : draft.templateId !== undefined ? 'create' : 'update'} onChange={e =>
              edit({ ...draft, fieldId: undefined, argument: '', templateId: e.target.value === 'create' ? templates[0]?.id ?? '' : undefined,
                notify: e.target.value === 'notify' ? 'creator' : undefined, assigneeId: undefined })}>
              <option value="update">{updateRow}</option>
              {!scheduled && <option value="create">{create}</option>}
              <option value="notify">{notify}</option>
            </select>
          </label>
          {draft.notify ? <>
            <label>{label('받는 사람', 'Recipient')}
              <select value={draft.assigneeId ?? ''} onChange={e => edit({ ...draft,
                notify: e.target.value ? 'assignee' : 'creator', assigneeId: e.target.value || undefined })}>
                <option value="">{creator} · {label('저장하면 나에게', 'Me when I save')}</option>
                {draft.watchId && assignees.map(p =>
                  <option key={p.id} value={p.id}>{p.name} · {label('해당 행 담당자', 'Row assignee')}</option>)}
              </select>
            </label>
            <small>{draft.watchId ? label('해당 행과 관련 열을 볼 수 있는 회원의 문서 알림함으로만 보냅니다.',
              'Only members with access to the row and relevant fields receive a notification in this document.')
              : label('새 행에는 담당자가 없어 규칙 저장자에게 보냅니다.', 'New rows have no assignee. The rule creator receives the notification.')}</small>
          </> : draft.templateId !== undefined ? <>
            {templates.length ? <label>{label('행 템플릿 선택', 'Choose row template')}
              <select required value={draft.templateId} onChange={e => edit({ ...draft, templateId: e.target.value })}>
                {templates.map(t => <option value={t.id} key={t.id}>{t.name}</option>)}
              </select>
            </label> : <small>{label('행 템플릿을 먼저 만드세요.', 'Create a row template first.')}</small>}
            {template && <small>{label('새 행 제목', 'New row title')} · {template.title}</small>}
          </> : <>
          <ActionEditor properties={properties.filter(p => p.id !== draft.watchId)} disabled={saving}
            draft={{ fieldId: draft.fieldId ?? '', argument: draft.argument, paused: false }}
            update={({ fieldId, argument }) => edit({ ...draft, fieldId, argument })} />
          {!properties.some(p => p.id !== draft.watchId && ['text', 'number', 'checkbox', 'select', 'status'].includes(p.kind)) &&
            <small>{label('텍스트, 숫자, 체크박스, 선택 또는 상태 속성을 먼저 추가하세요.',
              'Add a text, number, checkbox, select or status property first.')}</small>}
          </>}
        </fieldset>
        <small>{label('저장하면 내 권한으로 실행됩니다. 같은 셀은 마지막으로 저장한 규칙이 나중에 바꿉니다. 결과는 다른 규칙을 실행하지 않습니다.',
          'Saving uses your permissions. The most recently saved rule runs last. Results never trigger other rules.')}</small>
        <div className="drive-controls">
          <button type="button" className="drive-btn" onClick={close} disabled={saving}>{label('취소', 'Cancel')}</button>
          <button className="drive-btn primary" disabled={blocked || !draft.name.trim() || (!draft.argument && !draft.templateId && !draft.notify) || (scheduled && !time)}>
            {label('규칙 저장', 'Save rule')}</button>
        </div>
      </form> : rule && <>
        <label>{label('규칙 선택', 'Choose rule')}
          <select value={selected} disabled={saving || removing} onChange={e => { choose(e.target.value); fail(false); }}>
            {rules.map(r => <option value={r.id} key={r.id}>{r.name}</option>)}
          </select>
        </label>
        <section>
          <strong>{rule.paused ? <CirclePause size={17} aria-hidden /> : <CircleCheck size={17} aria-hidden />}
            {rule.paused ? label('일시 정지됨', 'Paused') : label('사용 중', 'Active')}</strong>
          <span>{rule.dueMinute !== undefined ? watch?.name + ' · ' + due + ' · ' + clock(rule.dueMinute) + ' KST'
            : watch ? watch.name + ' · ' + changed : added}</span>
          {rule.notify ? <span>{notify} → {rule.assigneeId ? assignees.find(p => p.id === rule.assigneeId)?.name : creator}</span>
            : template ? <span>{create} → {template.name}</span> : <span>{field?.name} → {display}</span>}
          {rule.templateChanged && <small>{label('템플릿이 변경되었습니다. 규칙을 다시 저장한 뒤 재개하세요.',
            'Template changed. Save the rule again before resuming.')}</small>}
        </section>
        {removing ? <>
          <p>{label('규칙과 실행 이력, 보낸 알림을 삭제할까요? 이미 변경한 값은 유지됩니다.',
            'Delete this rule, its history and its notifications? Existing values will stay.')}</p>
          <div className="drive-controls">
            <button className="drive-btn" disabled={saving} onClick={() => confirm(false)}>{label('취소', 'Cancel')}</button>
            <button className="drive-btn primary" disabled={blocked} onClick={() => change('remove')}>{label('삭제 확인', 'Confirm deletion')}</button>
          </div>
        </> : <>
          <div className="drive-controls">
            <button className="drive-btn" disabled={saving || rules.length >= 32} onClick={() => { choose(''); setTime('09:00'); edit(blank); }}>
              <Plus size={16} aria-hidden />{label('새 규칙', 'New rule')}</button>
            {canManage && <>
              <button className="drive-btn" disabled={saving} onClick={() => {
                setTime(clock(rule.dueMinute ?? 540));
                edit({ name: rule.name, watchId: rule.watchId, fieldId: rule.fieldId, argument: rule.argument,
                  notify: rule.notify, assigneeId: rule.assigneeId, templateId: rule.templateId, dueMinute: rule.dueMinute });
              }}>{label('편집', 'Edit')}</button>
              <button className="drive-btn" disabled={blocked || rule.templateChanged} onClick={() => change(rule.paused ? 'resume' : 'pause')}>
                {rule.paused ? label('재개', 'Resume') : label('일시 정지', 'Pause')}</button>
              <button className="drive-btn" disabled={saving} onClick={() => confirm(true)}>{label('삭제', 'Delete')}</button>
            </>}
          </div>
          {!canManage && <small>{label('등록자와 문서 소유자만 관리할 수 있습니다.', 'Only the creator and document owner can manage this rule.')}</small>}
          <strong>{label('실행 이력 · 최근 20건', 'History · Last 20 runs')}</strong>
          {!rule.runs.length && <small>{label('아직 실행 이력이 없습니다.', 'No runs yet.')}</small>}
          {rule.runs.map(run => <section key={run.attemptSeq}>
            <strong>{run.failure ? <CircleX size={17} aria-hidden /> : <CircleCheck size={17} aria-hidden />}
              {run.failure ? label('실행 실패', 'Failed') : label('실행 완료', 'Completed')}
              {run.eventSeq !== run.attemptSeq && label(' · 재시도', ' · Retry')}
              {run.previousDefinition && label(' · 이전 설정', ' · Previous settings')}</strong>
            <span>{view.pages.find(p => p.rowId === run.rowId)?.title}</span>
            {run.createdRowId && <span>{label('생성한 행', 'Created row')} → {view.pages.find(p => p.rowId === run.createdRowId)?.title}</span>}
            {run.dueOn && <small>{label('예정일', 'Due date')} · {run.dueOn} KST</small>}
            <small>{new Date(run.at).toLocaleString(i18n.language, { dateStyle: 'medium', timeStyle: 'short' })}</small>
            {run.failure && <small>{run.failure === 'access' ? label('권한과 잠금 상태를 확인하세요.', 'Check permissions and locks.')
              : label('변경한 값을 저장하지 못했습니다.', 'The change could not be saved.')}</small>}
            {run.retryable && canManage && !rule.paused &&
              <button className="drive-btn" disabled={blocked} onClick={() => change('retry', run.attemptSeq)}>
                {label('다시 시도', 'Retry')}</button>}
          </section>)}
        </>}
      </>}
      {error && <p role="alert">{label('권한과 입력값을 확인한 뒤 다시 시도하세요.', 'Check permissions and inputs and try again.')}</p>}
    </div>
  </Modal>, document.body);
}
