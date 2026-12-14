import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Modal } from '../Common';
import type { DatabaseChange, PropertyKind } from './commands';
import type { Page, PageControls, Property } from './editor';

export type Target =
  | { mode: 'create' }
  | { mode: 'manage'; propertyId: string }
  | { mode: 'cell'; propertyId: string; rowId: string };
type Props = {
  target: Target;
  sourceId?: string;
  restricted: boolean;
  structureLocked: boolean;
  properties: Property[];
  rows: Page[];
  view: PageControls;
  ready: boolean;
  close: () => void;
};

export function PropertyDialog({
  target,
  sourceId,
  restricted,
  structureLocked,
  properties,
  rows,
  view,
  ready,
  close,
}: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const cell = target.mode === 'cell';
  const prop = target.mode !== 'create' && properties.find((p) => p.id === target.propertyId);
  const row = cell && rows.find((r) => r.rowId === target.rowId);
  const value = row && prop ? row.values?.[prop.id] : undefined;
  const [base, review] = useState(view.headSeq);
  const [kind, choose] = useState<PropertyKind>(prop ? prop.kind : 'text');
  const [draft, edit] = useState(
    cell ? (value ?? (kind === 'checkbox' ? false : '')) : prop ? prop.name : '',
  );
  const [changed, markChanged] = useState(false);
  const [saving, pending] = useState(false);
  const [deleting, confirmDelete] = useState(false);
  const [error, fail] = useState('');
  const stale = view.headSeq !== base;
  const unavailable = !sourceId || (target.mode !== 'create' && !prop) || (cell && !row);
  const locked = !view.canEdit || (cell && prop && prop.readOnly) || (row && (row.rowReadOnly || row.state !== 'active'));
  const structureBlocked = !cell && (restricted || structureLocked);
  const blocked = structureBlocked || saving || stale || !ready || Boolean(locked) || unavailable;
  const numberError =
    cell && kind === 'number' && draft !== '' && !/^-?[0-9]+(?:\.[0-9]+)?$/.test(String(draft));
  const title = deleting
    ? label('속성 삭제', 'Delete property')
    : cell
      ? label('값 편집', 'Edit value')
      : target.mode === 'create'
        ? label('속성 추가', 'Add property')
        : label('속성 관리', 'Manage property');
  useEffect(() => {
    const guard = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', guard);
    return () => window.removeEventListener('beforeunload', guard);
  }, []);
  // 새 권한을 확인하기 전에는 이전 이름과 값은 물론 저장 전 입력도 렌더링하지 않는다.
  if (view.checkingColumns) return null;
  function send(change: DatabaseChange) {
    if (blocked || !sourceId) return;
    fail('');
    pending(true);
    const accepted = view.run({ action: 'database', sourceId, change }, (code) => {
      if (!code) close();
      else {
        pending(false);
        fail(code);
      }
    });
    if (!accepted) {
      pending(false);
      fail('NOT_READY');
    }
  }
  function submit() {
    if (target.mode === 'cell')
      send({ action: 'setValue', propertyId: target.propertyId, rowId: target.rowId, value: draft });
    else if (target.mode === 'create')
      send({ action: 'createProperty', kind, name: String(draft).trim() });
    else if (deleting)
      send({ action: 'deleteProperty', propertyId: target.propertyId, confirm: true });
    else send({ action: 'renameProperty', propertyId: target.propertyId, name: String(draft).trim() });
  }
  const message = () => {
    if (error === 'PROPERTY_PROTECTED')
      return label(
        '잠금·보관·휴지통 상태의 행에 값이 있습니다. 해당 행을 복원하거나 잠금을 해제해 주세요.',
        'Restore or unlock the affected rows before deleting this property.',
      );
    if (error === 'NAME_CONFLICT') return label('이미 있는 속성 이름입니다.', 'Name already used.');
    if (error === 'INVALID_PROPERTY')
      return label('속성 이름과 입력값을 확인해 주세요.', 'Check the property name and value.');
    return label('최신 내용을 불러온 뒤 다시 시도해 주세요.', 'Wait for updates and try again.');
  };
  const latest = cell
    ? typeof value === 'boolean'
      ? value
        ? label('선택됨', 'Checked')
        : label('해제됨', 'Unchecked')
      : value ?? label('비어 있음', 'Empty')
    : prop && prop.name;
  return createPortal(
    <Modal title={title} close={() => !saving && close()}>
      <form
        className="page-form db-form"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        {unavailable ? (
          <>
            <p role="alert">
              {label('행 또는 속성을 열 수 없습니다.', 'Row or property unavailable.')}
            </p>
            {changed && typeof draft === 'string' && (
              <label>
                {label('저장되지 않은 입력', 'Unsaved input')}
                <input readOnly value={draft} onFocus={(e) => e.target.select()} />
              </label>
            )}
          </>
        ) : (
          <>
            {target.mode === 'create' && (
              <label>
                {label('속성 유형', 'Property type')}
                <select
                  value={kind}
                  disabled={saving}
                  onChange={(e) => choose(e.target.value as PropertyKind)}
                >
                  <option value="text">{label('텍스트', 'Text')}</option>
                  <option value="number">{label('숫자', 'Number')}</option>
                  <option value="checkbox">{label('체크박스', 'Checkbox')}</option>
                </select>
              </label>
            )}
            {deleting && prop ? (
              <p>
                {label(
                  '‘' + prop.name + '’ 속성과 모든 행의 해당 값이 삭제됩니다. 실행 취소할 수 없습니다.',
                  'Deleting “' + prop.name + '” removes its values from every row. This cannot be undone.',
                )}
              </p>
            ) : (
              <>
                {row && <strong>{row.title}</strong>}
                <label>
                  {cell && prop ? prop.name : label('속성 이름', 'Property name')}
                  {typeof draft === 'boolean' ? (
                    <span>
                      <input
                        autoFocus
                        type="checkbox"
                        disabled={saving}
                        checked={draft}
                        onChange={(e) => edit(e.target.checked)}
                      />
                      {draft ? label('선택됨', 'Checked') : label('해제됨', 'Unchecked')}
                    </span>
                  ) : (
                    <input
                      autoFocus
                      required
                      disabled={saving}
                      inputMode={cell && kind === 'number' ? 'decimal' : 'text'}
                      maxLength={cell ? (kind === 'number' ? 128 : 2048) : 80}
                      value={draft}
                      onChange={(e) => {
                        markChanged(true);
                        edit(e.target.value);
                      }}
                    />
                  )}
                </label>
                {numberError && (
                  <p role="alert">
                    {label('정수 또는 소수를 입력해 주세요.', 'Enter an integer or decimal.')}
                  </p>
                )}
              </>
            )}
            {locked ? (
              <p role="alert">{label('현재 읽기 전용입니다.', 'Currently read-only.')}</p>
            ) : structureBlocked && restricted ? (
              <p role="alert">
                {label(
                  '공유 편집자는 내용만 편집할 수 있습니다. 입력은 유지됩니다. 구조 편집 권한이 돌아오면 최신 내용을 확인하고 저장해 주세요.',
                  'Shared editors can only edit content. Your draft is kept. Review it when structure access returns.',
                )}
              </p>
            ) : structureBlocked ? (
              <p role="alert">
                {label(
                  'DB 구조가 잠겼습니다. 입력은 유지됩니다. 잠금 해제 후 최신 내용을 확인하고 다시 저장해 주세요.',
                  'The database structure is locked. Your draft is kept. After unlocking, review the latest changes and save again.',
                )}
              </p>
            ) : stale ? (
              <>
                <p role="alert">
                  {label('문서가 변경되었습니다.', 'The document changed.')}
                  {latest && label(' 현재 내용은 ', ' Current content is ') + latest}
                </p>
                <button
                  type="button"
                  className="drive-btn"
                  disabled={!ready || saving}
                  onClick={() => {
                    review(view.headSeq);
                    fail('');
                    confirmDelete(false);
                  }}
                >
                  {label('최신 내용 확인 후 입력 유지', 'Keep draft after review')}
                </button>
              </>
            ) : error ? (
              <p role="alert">{message()}</p>
            ) : null}
            <div className="drive-controls">
              {target.mode === 'manage' && !deleting && (
                <button
                  type="button"
                  className="drive-btn"
                  disabled={blocked}
                  onClick={() => confirmDelete(true)}
                >
                  {label('속성 삭제', 'Delete property')}
                </button>
              )}
              {cell && value !== undefined && (
                <button
                  type="button"
                  disabled={blocked}
                  className="drive-btn"
                  onClick={() =>
                    send({ action: 'clearValue', propertyId: target.propertyId, rowId: target.rowId })
                  }
                >
                  {label('값 지우기', 'Clear value')}
                </button>
              )}
              <button
                type="button"
                className="drive-btn"
                disabled={saving}
                onClick={() => (deleting ? confirmDelete(false) : close())}
              >
                {label('취소', 'Cancel')}
              </button>
              <button
                type="submit"
                className={'drive-btn ' + (deleting ? 'danger' : 'primary')}
                disabled={blocked || (!deleting && (numberError || !String(draft).trim()))}
              >
                {deleting ? label('삭제 확인', 'Confirm deletion') : label('저장', 'Save')}
              </button>
            </div>
          </>
        )}
      </form>
    </Modal>,
    document.body,
  );
}
