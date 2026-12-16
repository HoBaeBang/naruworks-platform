import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUpRight, FilePlus2, Plus } from 'lucide-react';
import { RepeatEditor, RepeatSummary } from './RowRepeat';
import { Modal } from '../Common';
import { sourceActive } from './SourceLinks';
import { calendarDate } from './propertyFields';
import type { Page, PageControls, Property } from './editor';
import type { RowTemplate, DatabaseChange } from './commands';
import './rowTemplates.css';

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => en ? english : ko;
}

type Props = {
  source: Page; view: PageControls; seq: number; documentId: string; ready: boolean; close: () => void;
};
const blank: RowTemplate = { id: '', name: '', title: '', body: '', fields: [] };
const supported = new Set(['text', 'number', 'checkbox', 'date', 'dateRange', 'select', 'status']);
const today = '{{date}}';
const sameDay = today + '/' + today;

function validValue(kind: string, raw: string, expanded: string) {
  if (kind === 'date') return calendarDate(expanded);
  if (kind === 'dateRange') {
    const [from, until, ...rest] = expanded.split('/');
    return (!raw.includes('{{') || raw === sameDay) && !rest.length &&
      calendarDate(from) && calendarDate(until) && from <= until;
  }
  if (kind === 'number') return raw.length <= 128 && /^-?\d+(\.\d+)?$/.test(raw);
  return [...expanded].length <= 2048;
}

function Field({ property, value, update }: { property: Property; value: string; update: (s: string) => void }) {
  const label = useLabel();
  const { kind, options, name } = property;
  if (options || kind === 'checkbox') {
    return <label>{name}
      <select value={value} onChange={e => update(e.target.value)}>
        <option value="">{label('기본값 없음', 'No default')}</option>
        {options?.map(o => <option key={o.id} value={o.id}>{o.name}</option>)}
        {kind === 'checkbox' && <>
          <option value="true">{label('체크', 'Checked')}</option>
          <option value="false">{label('체크 해제', 'Unchecked')}</option>
        </>}
      </select>
    </label>;
  }
  const date = kind === 'date' || kind === 'dateRange';
  const placeholder = kind === 'date' ? 'YYYY-MM-DD' : kind === 'dateRange' ? 'YYYY-MM-DD/YYYY-MM-DD'
    : kind === 'number' ? '0' : label('기본값 없음', 'No default');
  return <div className="template-field">
    <label>{name}<input value={value} placeholder={placeholder} maxLength={kind === 'number' ? 128 : 2048}
      onChange={e => update(e.target.value)} /></label>
    {date && <button type="button" className="drive-btn" onClick={() => update(kind === 'date' ? today : sameDay)}>
      {label('생성일', 'Creation date')}</button>}
  </div>;
}

export default function RowTemplates({ source, view, seq, documentId, ready, close }: Props) {
  const label = useLabel();
  const enabled = view.canEdit && !source.structureLocked && sourceActive(source, view.pages);
  const manage = enabled && (view.isOwner || (source.sharedStructureEditable !== false && !source.rowsLimited && !source.columnsLimited));
  const templates = source.rowTemplates ?? [];
  const [selected, choose] = useState(templates[0]?.id);
  const [draft, edit] = useState<RowTemplate | undefined>(templates.length ? undefined : blank);
  const [schedule, scheduling] = useState(false);
  const [deleting, confirm] = useState(false);
  const [created, complete] = useState('');
  const [saving, pending] = useState(false);
  const [error, fail] = useState('');
  const [now] = useState(() => new Date(Date.now() + 9 * 3600000).toISOString());
  const expand = (raw: string) => raw.replaceAll(today, now.slice(0, 10)).replaceAll('{{time}}', now.slice(11, 16));
  const template = draft ?? templates.find(t => t.id === selected);
  const name = label('행 템플릿', 'Row templates');
  if (created) return createPortal(<Modal title={name} close={close}>
    <div className="page-form"><p role="status">{label('새 행을 만들었습니다.', 'Row created.')}</p>
      <a data-page-link="" className="drive-btn" href={'/docs/' + documentId + '/pages/' + created}>
        {label('새 행 열기', 'Open new row')} <ArrowUpRight size={16} aria-hidden /></a>
    </div>
  </Modal>, document.body);
  if (!template || (draft && !manage) || view.headSeq !== seq) return createPortal(
    <Modal title={name} close={close}><p role="alert">{label('문서가 변경되었습니다. 창을 다시 열어 주세요.',
      'The document changed. Reopen to review.')}</p></Modal>, document.body);
  const { id, title, body, fields } = template;
  const inUse = source.automations?.some(rule => rule.templateId === id);
  const props = source.properties?.filter(p => supported.has(p.kind)) ?? [];
  const values = new Map(fields.map(f => [f.propertyId, f.value]));
  const defaults = props.filter(p => values.has(p.id));
  const writable = enabled && fields.length === defaults.length && defaults.every(p => !p.readOnly);
  const invalidToken = [title, body, ...values.values()].some(t => /{{{|}}}/.test(t) || /{{|}}/.test(expand(t)));
  const invalid = invalidToken || /\p{Cc}/u.test(title + body.replaceAll('\n', '') + [...values.values()].join('')) || [...expand(title)].length > 200 || [...expand(body)].length > 8192 ||
    body.split('\n').length > 64 || fields.length > 32 ||
    defaults.some(p => !validValue(p.kind, values.get(p.id)!, expand(values.get(p.id)!)));
  const blocked = !ready || saving || (deleting && inUse) || (draft || deleting ? !manage : !writable)
    || !!(draft && (invalid || !draft.name.trim() || !title.trim()));
  function submit(repeat?: DatabaseChange) {
    if (blocked || !source.sourceId) return;
    const change: DatabaseChange = repeat ?? (draft
      ? { action: 'saveRowTemplate', templateId: id || undefined, name: draft.name.trim(), title, body, fields }
      : deleting ? { action: 'deleteRowTemplate', templateId: id }
      : { action: 'applyRowTemplate', templateId: id, pageId: crypto.randomUUID() });
    pending(true);
    fail('');
    if (!view.run({ action: 'database', sourceId: source.sourceId, change }, code => {
      pending(false);
      if (code) fail(code);
      else if (change.action === 'applyRowTemplate') complete(change.pageId);
      else close();
    })) {
      pending(false);
      fail('NOT_READY');
    }
  }
  if (schedule && manage) return createPortal(
    <Modal title={label('반복 예약', 'Schedule repeat')} close={() => { if (!saving) close(); }}>
      <RepeatEditor template={template} blocked={blocked} submit={submit} error={!!error} owner={view.isOwner}
        back={() => { if (!saving) { scheduling(false); fail(''); } }} />
    </Modal>, document.body);
  return createPortal(<Modal title={name} close={() => { if (!saving) close(); }}>
    <form className="page-form db-form row-templates" onSubmit={event => { event.preventDefault(); submit(); }}>
      <strong>{source.title}</strong>
      {draft ? <div className="row-template-fields">
        <label>{label('템플릿 이름', 'Template name')}
          <input required maxLength={80} disabled={saving} value={draft.name} onChange={e => edit({ ...draft, name: e.target.value })} /></label>
        <label>{label('행 제목', 'Row title')}
          <input required maxLength={200} disabled={saving} value={title} onChange={e => edit({ ...draft, title: e.target.value })} /></label>
        <label>{label('본문', 'Body')}
          <textarea rows={3} maxLength={8192} disabled={saving} value={body} onChange={e => edit({ ...draft, body: e.target.value })} /></label>
        <p>{label('제목·본문·텍스트에 {{date}}와 {{time}}을 입력하면 생성 날짜와 시각으로 바뀝니다.',
          'Use {{date}} and {{time}} in titles, body or text for the creation date and time.')}</p>
        {!!props.length && <fieldset disabled={saving}>
          <legend>{label('속성 기본값', 'Property defaults')}</legend>
          {props.map(p => <Field key={p.id} property={p} value={values.get(p.id) ?? ''} update={value => {
            const next = fields.filter(f => f.propertyId !== p.id);
            if (value) next.push({ propertyId: p.id, value });
            edit({ ...draft, fields: next });
          }} />)}
        </fieldset>}
      </div> : <>
        <label>{label('템플릿 선택', 'Choose template')}
          <select value={id} disabled={saving || deleting} onChange={e => { choose(e.target.value); fail(''); }}>
            {templates.map(t => <option key={t.id} value={t.id}>{t.name}</option>)}
          </select></label>
        {manage && !deleting && <div className="drive-controls">
          <button type="button" className="drive-btn" disabled={saving} onClick={() => edit(blank)}>
            <Plus size={15} aria-hidden />{label('새 템플릿', 'New template')}</button>
          <button type="button" className="drive-btn" disabled={saving} onClick={() => edit(template)}>{label('편집', 'Edit')}</button>
          <button type="button" className="drive-btn" disabled={saving} onClick={() => confirm(true)}>{label('삭제', 'Delete')}</button>
        </div>}
      </>}
      <section className="row-template-preview">
        <small>{label('미리보기 · 생성 시 한국 시간 적용', 'Preview · Korean time at creation')}</small>
        <strong>{expand(title).trim() || label('행 제목', 'Row title')}</strong>
        {body && <div>{expand(body)}</div>}
        {defaults.map(p => {
          const v = values.get(p.id)!;
          return <div key={p.id}><bdi>{p.name}</bdi> · {p.options?.find(o => o.id === v)?.name
            ?? (p.kind === 'checkbox' ? v === 'true' ? label('체크', 'Checked') : label('체크 해제', 'Unchecked') : expand(v))}</div>;
        })}
      </section>
      {!deleting && !draft && (manage || template.repeat) &&
        <RepeatSummary repeat={template.repeat} show={manage && !saving ? () => scheduling(true) : undefined} />}
      {draft?.repeat && <p>{label('저장하면 반복 예약이 일시 정지됩니다.', 'Saving pauses the repeat schedule.')}</p>}
      {draft && inUse && <p>{label('저장하면 연결된 자동화가 정지됩니다. 변경한 내용을 확인하고 규칙을 다시 저장하세요.',
        'Saving pauses linked automations. Review and save their rules again.')}</p>}
      {deleting && inUse && <p role="alert">{label('자동화에서 이 템플릿을 먼저 해제하세요.', 'Remove this template from automations first.')}</p>}
      {deleting && !inUse && template.repeat && <p>{label('반복 예약도 함께 해제됩니다.', 'This will also remove the schedule.')}</p>}
      {deleting && !inUse && <p>{label('템플릿을 삭제할까요? 이미 만든 행은 유지됩니다.', 'Delete this template? Existing rows will stay.')}</p>}
      {draft && invalid && <p role="alert">{invalidToken ? label('변수는 {{date}}와 {{time}}만 지원합니다.', 'Use only {{date}} and {{time}}.')
        : label('제목 200자, 본문 64줄·8,192자, 속성 32개 한도와 기본값 형식을 확인하세요.',
          'Check defaults and limits of 200 title characters, 64 lines, 8,192 body characters and 32 properties.')}</p>}
      {error && <p role="alert">{error === 'NAME_CONFLICT' ? label('이미 사용 중인 이름입니다.', 'This name is in use.')
        : label('권한과 입력값을 확인한 뒤 다시 시도해 주세요.', 'Check permissions and inputs and try again.')}</p>}
      {!writable && !draft && <p>{label('지금은 미리보기만 가능합니다.', 'Preview only.')}</p>}
      <div className="drive-controls">
        <button type="button" className="drive-btn" disabled={saving} onClick={close}>{label('취소', 'Cancel')}</button>
        <button className="drive-btn primary" disabled={blocked}>
          {!draft && !deleting && <FilePlus2 size={16} aria-hidden />}
          {draft ? label('저장', 'Save') : deleting ? label('템플릿 삭제', 'Delete template') : label('행 만들기', 'Create row')}
        </button>
      </div>
    </form>
  </Modal>, document.body);
}
