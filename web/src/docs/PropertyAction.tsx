import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { BadgeCheck, CirclePause, Play } from 'lucide-react';
import { Modal } from '../Common';
import type { ButtonDefinition, DatabaseChange } from './commands';
import type { Page, PageControls, Property } from './editor';

function useLabel() {
  const { i18n } = useTranslation();
  return (ko: string, en: string) => i18n.language === 'en' ? en : ko;
}

export function ButtonEditor({ properties, titleId, draft, disabled, update }: {
  properties: Property[]; titleId: string; draft: ButtonDefinition; disabled: boolean;
  update: (draft: ButtonDefinition) => void;
}) {
  const label = useLabel();
  return <>
    <ActionEditor properties={properties} titleId={titleId} draft={draft} disabled={disabled} update={update} />
    <label><span>
      <input type="checkbox" checked={draft.paused} disabled={disabled}
        onChange={e => update({ ...draft, paused: e.target.checked })} />
      {label('실행 일시중지', 'Pause execution')}
    </span></label>
    <small>{label('이 표 안에서만 동작합니다. 실행할 때마다 변경 내용을 확인합니다.',
      'Runs only in this table. Each run requires confirmation.')}</small>
  </>;
}

export function ActionEditor({ properties, titleId, draft, disabled, update }: {
  properties: Property[]; titleId?: string; draft: ButtonDefinition; disabled: boolean;
  update: (draft: ButtonDefinition) => void;
}) {
  const label = useLabel();
  const fields = properties.filter(p => ['text', 'number', 'checkbox', 'status', 'select'].includes(p.kind));
  const field = fields.find(p => p.id === draft.fieldId);
  const create = draft.fieldId === titleId;
  return <>
    <label>{titleId ? label('버튼 동작', 'Button action') : label('변경할 속성', 'Property to update')}
      <select required value={draft.fieldId} disabled={disabled} onChange={e => {
        const id = e.target.value;
        update({ ...draft, fieldId: id, argument: '' });
      }}>
        <option value="">{label('동작 선택', 'Choose an action')}</option>
        {titleId && <option value={titleId}>{label('새 행 만들기', 'Create row')}</option>}
        <optgroup label={label('현재 행의 값 변경', 'Update this row')}>
          {fields.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
        </optgroup>
      </select>
    </label>
    {(create || field) && <label>{create ? label('새 행 제목', 'New row title') : label('변경할 값', 'New value')}
      {field?.kind === 'checkbox' || field?.options ? (
        <select required disabled={disabled} value={draft.argument} onChange={e => update({ ...draft, argument: e.target.value })}>
          <option value="">{label('값 선택', 'Choose a value')}</option>
          {field.kind === 'checkbox' ? <>
            <option value="true">{label('선택됨', 'Checked')}</option>
            <option value="false">{label('해제됨', 'Unchecked')}</option>
          </> : field.options?.map(o => <option value={o.id} key={o.id}>{o.name}</option>)}
        </select>
      ) : (
        <input required disabled={disabled} value={draft.argument} inputMode={field?.kind === 'number' ? 'decimal' : 'text'}
          maxLength={create ? 200 : field?.kind === 'number' ? 128 : 2048}
          onChange={e => update({ ...draft, argument: e.target.value })} />
      )}
    </label>}
  </>;
}

export function ActionCell({ prop, row, source, view, ready }: {
  prop: Property; row: Page; source: Page; view: PageControls; ready: boolean;
}) {
  const label = useLabel();
  const [base, open] = useState<number>();
  const [date, choose] = useState('');
  const [saving, pending] = useState(false);
  const [error, fail] = useState('');
  const button = prop.button;
  const verification = row.verifications?.[prop.id];
  const history = row.buttonRuns?.[prop.id] ?? [];
  const verify = prop.kind === 'verification';
  const field = source.properties?.find(p => p.id === button?.fieldId);
  const create = button && button.fieldId === source.titlePropertyId;
  const allowed = view.canEdit && !view.checkingColumns && !prop.readOnly && row.state === 'active'
    && !row.rowReadOnly && (verify || create || (field && !field.readOnly));
  const actor = (name: string) => name === '미확인' ? label(name, 'Unknown') :
    name === '탈퇴 회원' ? label(name, 'Former member') : name;
  const timestamp = (value: string) => new Date(value).toLocaleString(label('ko-KR', 'en-US'), {
    dateStyle: 'medium', timeStyle: 'short', timeZone: 'Asia/Seoul',
  }) + ' KST';
  const status = !verification ? label('미검증', 'Unverified') : verification.cancelled ? label('검증 취소됨', 'Revoked') :
    verification.expired ? label('만료됨', 'Expired') : label('검증 완료', 'Verified');
  const value = field?.kind === 'checkbox' ? (button?.argument === 'true' ? label('선택됨', 'Checked') : label('해제됨', 'Unchecked')) :
    field?.options ? field.options.find(o => o.id === button?.argument)?.name : button?.argument;
  const action = button?.paused ? label('일시중지', 'Paused') : label('실행', 'Run');
  const Icon = verify ? BadgeCheck : button?.paused ? CirclePause : Play;
  const summary = <>
    <span><Icon aria-hidden size={15} />{verify ? status : button ? action : label('실행 불가', 'Unavailable')}</span>
    {verify && verification && <small>{actor(verification.actor)} · {verification.expiresOn} KST</small>}
    {!verify && allowed && history.length > 0 && <small>{label('실행 완료', 'Completed')} · {actor(history[0].actor)}</small>}
  </>;
  const close = () => { if (!saving) open(undefined); };
  const stale = base !== view.headSeq;
  const blocked = !allowed || saving || !ready || stale;
  function submit(cancel: boolean) {
    if (blocked || !source.sourceId || !row.rowId || button?.paused || (verify && !cancel && !date)) return;
    const ids = { propertyId: prop.id, rowId: row.rowId };
    const change: DatabaseChange = !verify ? { action: 'runButton', ...ids, confirm: true } :
      cancel ? { action: 'cancelVerification', ...ids } : { action: 'verifyRow', ...ids, expiresOn: date };
    pending(true);
    fail('');
    if (!view.run({ action: 'database', sourceId: source.sourceId, change }, code => {
      pending(false);
      if (code) fail(code);
      else open(undefined);
    })) {
      pending(false);
      fail('NOT_READY');
    }
  }
  if (!allowed) return <div className="db-action">{verify ? summary : label('실행 불가', 'Unavailable')}</div>;
  return <>
    <button className="db-action" disabled={!ready} aria-label={[row.title, prop.name, verify ? status : action].join(' · ')}
      onClick={() => { open(view.headSeq); choose(''); fail(''); }}>{summary}</button>
    {base !== undefined && createPortal(
      <Modal title={verify ? label('행 검증', 'Verify row') : label('버튼 실행 확인', 'Confirm action')} close={close}>
        <form className="page-form db-form" onSubmit={e => { e.preventDefault(); submit(false); }}>
          <strong>{row.title} · {prop.name}</strong>
          {stale ? <p role="alert">{label('내용이 변경되었습니다. 창을 닫고 다시 확인하세요.',
            'Content changed. Close and review again.')}</p> : verify ? <>
            <p>{status}{verification && ' · ' + actor(verification.actor) + ' · ' + timestamp(verification.at)}</p>
            {verification && <small>{label('선택한 만료일 ', 'Selected expiry ')}{verification.expiresOn} KST</small>}
            <label>{label('만료일 (KST)', 'Expiry date (KST)')}
              <input autoFocus required type="date" min="0001-01-01" max="9999-12-31" disabled={saving}
                value={date} onChange={e => { choose(e.target.value); fail(''); }} />
            </label>
            <small>{label('선택한 날짜가 끝날 때까지 유효합니다. 서버의 한국시간(KST)을 따릅니다.',
              'Valid through the selected day in server time (KST).')}</small>
          </> : <>
            <div className="db-action-preview">
              <small>{create ? label('이 표에 새 행 만들기', 'Create a row in this table') :
                label('현재 행의 값 변경', 'Update this row')}</small>
              <strong>{create ? source.title : field?.name} → {value}</strong>
            </div>
            {button?.paused && <p>{label('일시중지된 버튼입니다.', 'This button is paused.')}</p>}
            <details className="db-runs">
              <summary>{label('실행 이력', 'Run history')}</summary>
              {history.length ? history.map((item, i) => {
                const target = item.createdRowId ? view.pages.find(p => p.rowId === item.createdRowId)?.title :
                  source.properties?.find(p => p.id === item.fieldId)?.name;
                return <div key={i}>
                  {item.createdRowId ? label('행 생성 완료', 'Row created') : label('값 설정 완료', 'Value set')} · {target}
                  <small>{actor(item.actor)} · {timestamp(item.at)}</small>
                </div>;
              }) : <p>{label('표시할 실행 기록이 없습니다.', 'No runs to display.')}</p>}
            </details>
          </>}
          {error && <p role="alert">{error === 'INVALID_VERIFICATION' ?
            label('오늘 또는 이후 날짜를 선택하세요.', 'Choose today or later in KST.') :
            label('처리하지 못했습니다. 권한과 최신 내용을 확인하세요.', 'Action failed. Check access and current content.')}</p>}
          <div className="drive-controls">
            {verify && verification && !verification.cancelled && <button type="button" className="drive-btn"
              disabled={blocked} onClick={() => submit(true)}>{label('검증 취소', 'Revoke verification')}</button>}
            <button type="button" className="drive-btn" disabled={saving} onClick={close}>{label('닫기', 'Close')}</button>
            <button type="submit" className="drive-btn primary" disabled={blocked || (verify ? !date : button?.paused)}>
              {verify ? label('검증하기', 'Verify') : label('실행 확인', 'Confirm run')}
            </button>
          </div>
        </form>
      </Modal>, document.body)}
  </>;
}
