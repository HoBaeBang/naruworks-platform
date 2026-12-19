import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ScheduleRule } from './TaskLinks';
import { Modal } from '../Common';
import { fieldError, displayField, readLocation, writeLocation } from './propertyFields';
import { ButtonEditor } from './PropertyAction';
import { CalculationEditor, type Calculation } from './PropertyCalculation';
import { RelationPicker, relationTargets } from './PropertyRelation';
import { sourceActive } from './SourceLinks';
import { AssigneePicker } from './AssigneePicker';
import { mergeDefinition } from './optionMerge';
import { OptionEditor, OptionPicker } from './PropertyOptions';
import { rowRecords, stageNames, type DatabaseChange, type PropertyKind, type OptionDraft, type PropertyValue } from './commands';
import type { Page, PageControls, Property } from './editor';

export type Target =
  | { mode: 'create' }
  | { mode: 'manage'; propertyId: string }
  | { mode: 'cell'; propertyId: string; rowId: string; file?: boolean; coordinates?: { latitude: string; longitude: string } };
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
  const stages = stageNames[i18n.language === 'en' ? 'en' : 'ko'];
  const cell = target.mode === 'cell';
  const prop = target.mode !== 'create' && properties.find((p) => p.id === target.propertyId);
  const row = cell && rows.find((r) => r.rowId === target.rowId);
  const value = row && prop ? row.values?.[prop.id] : undefined;
  const [base, review] = useState(view.headSeq);
  const [kind, choose] = useState<PropertyKind>(prop ? prop.kind : 'text');
  const [button, setButton] = useState(prop && prop.button || { fieldId: '', argument: '', paused: false });
  const titleId = view.pages.find(p => p.sourceId === sourceId && p.titlePropertyId)?.titlePropertyId;
  const calculating = kind === 'formula' || kind === 'rollup';
  const [calculation, setCalculation] = useState<Calculation>({
    expression: prop && prop.expression || '', inputIds: prop && prop.inputIds || [],
  });
  const relation = kind === 'relation';
  const [targetId, setTarget] = useState(prop && prop.targetId || '');
  const [inverseName, setInverse] = useState(prop && prop.inverseName || '');
  const targets = relation && !cell ? relationTargets(view, sourceId) : [];
  const targetTable = relation && view.pages.find(p => p.titlePropertyId && p.sourceId === targetId);
  const originalIds = Array.isArray(value) ? value : [];
  const [selection, select] = useState(originalIds);
  const add = selection.filter(id => !originalIds.includes(id));
  const remove = originalIds.filter(id => !selection.includes(id));
  const assigning = cell && kind === 'assignee';
  const [searchVersion, refresh] = useState(0);
  const selectable = kind === 'select' || kind === 'multiSelect' || kind === 'status';
  const current = prop ? prop.options ?? [] : [];
  const definition = { name: prop ? prop.name : '', options: current };
  const [original, remember] = useState(definition);
  const [options, update] = useState<OptionDraft[]>(current);
  const locating = cell && (kind === 'location' || kind === 'place');
  const [point, setPoint] = useState(() => ({
    ...readLocation(kind, locating ? String(value ?? '') : ''),
    ...(target.mode === 'cell' && target.coordinates),
  }));
  const [input, edit] = useState<PropertyValue>(
    assigning ? '' : cell ? (value ?? (selectable ? [] : kind === 'checkbox' ? false : '')) : prop ? prop.name : '',
  );
  const draft = locating ? writeLocation(point, kind === 'place') : input;
  const [changed, markChanged] = useState(false);
  const [saving, pending] = useState(false);
  const [deleting, confirmDelete] = useState(false);
  const [error, fail] = useState('');
  const stale = view.headSeq !== base;
  const unavailable = !sourceId || (target.mode !== 'create' && !prop) || (cell && !row);
  const relationBlocked = relation && (cell
    ? !targetTable || !sourceActive(targetTable, view.pages)
    : Boolean(targetId) && !targets.some(t => t.sourceId === targetId));
  const locked = relationBlocked || !view.canEdit || (cell && prop && prop.readOnly) || (row && (row.rowReadOnly || row.state !== 'active'));
  const structureBlocked = !cell && (restricted || structureLocked);
  const blocked = structureBlocked || saving || stale || !ready || Boolean(locked) || unavailable;
  const inputError = cell && typeof draft === 'string' && draft ? fieldError(kind, draft, label) : '';
  const [start = '', end = ''] = typeof draft === 'string' && kind === 'dateRange' ? draft.split('/') : [];
  const contact = cell && (kind === 'url' || kind === 'email' || kind === 'phone');
  const separateLatest = contact || locating;
  const inputMode = !cell ? 'text' : kind === 'number' ? 'decimal' : kind === 'phone' ? 'tel'
    : kind === 'email' || kind === 'url' ? kind : 'text';
  const names = options.map((o) => o.name.trim().toLowerCase());
  const duplicate = names.some((name, i) => name && names.indexOf(name) !== i);
  const invalidOptions = selectable && !cell && (duplicate || names.includes(''));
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
        if (assigning) {
          edit('');
          refresh((version) => version + 1);
        }
        fail(code);
      }
    });
    if (!accepted) {
      pending(false);
      fail('NOT_READY');
    }
  }
  function changeInput(text: string) {
    markChanged(true);
    edit(text);
    fail('');
  }
  const invalidCalculation = calculating && (!calculation.expression.trim() || calculation.inputIds.includes('') ||
    (kind === 'rollup' && calculation.inputIds.length !== (calculation.expression === 'count' ? 1 : 2)));
  const invalidDraft = relation
    ? cell ? !add.length && !remove.length : !targetId || !inverseName.trim() || !String(draft).trim()
    : (kind === 'button' && (!button.fieldId || !button.argument.trim())) || invalidCalculation || invalidOptions || inputError !== '' || !String(draft).trim();
  function submit() {
    if (!deleting && invalidDraft) return;
    const definition = selectable ? { options } : {};
    if (kind === 'button' && !deleting) {
      send({ action: 'saveButton', name: String(draft).trim(), ...button,
        ...(target.mode === 'manage' ? { propertyId: target.propertyId } : {}) });
      return;
    }
    if (calculating) {
      if (target.mode === 'manage' && deleting)
        send({ action: 'deleteCalculation', propertyId: target.propertyId, confirm: true });
      else send({ action: 'saveCalculation', kind, name: String(draft).trim(), ...calculation,
        ...(target.mode === 'manage' ? { propertyId: target.propertyId } : {}) });
      return;
    }
    if (relation) {
      const name = String(draft).trim();
      if (target.mode === 'cell') send({ action: 'changeRelations', propertyId: target.propertyId, rowId: target.rowId, add, remove });
      else if (target.mode === 'create') send({ action: 'createRelation', targetId, name, inverseName: inverseName.trim() });
      else if (deleting) send({ action: 'deleteRelation', targetId, propertyId: target.propertyId, confirm: true });
      else send({ action: 'editRelation', targetId, propertyId: target.propertyId, name, inverseName: inverseName.trim() });
      return;
    }
    if (target.mode === 'cell')
      send({ action: 'setValue', propertyId: target.propertyId, rowId: target.rowId, value: draft });
    else if (target.mode === 'create')
      send({ action: 'createProperty', ...definition, kind, name: String(draft).trim() });
    else if (deleting)
      send({ action: 'deleteProperty', propertyId: target.propertyId, confirm: true });
    else send({ action: 'renameProperty', ...definition, propertyId: target.propertyId, name: String(draft).trim() });
  }
  const message = () => {
    if (error === 'ROW_TEMPLATE_IN_USE')
      return label('행 템플릿의 기본값을 먼저 해제하세요.',
        'Remove the row template default first.');
    if (error === 'BUTTON_IN_USE')
      return label('버튼이 사용 중입니다. 버튼 설정에서 이 열이나 선택지를 먼저 변경하세요.',
        'A button uses this field or option. Update the button first.');
    if (error === 'INVALID_CALCULATION')
      return label('식의 문법과 참조를 확인하세요. 참조 16개, 식 512자, 연산·항 128개, 괄호 등 중첩 16단계까지 지원합니다.',
        'Check syntax and references. Use up to 16 references, 512 characters, 128 terms and operators, and 16 nesting levels.');
    if (error === 'ASSIGNEE_UNAVAILABLE')
      return label('담당자가 변경되었거나 접근할 수 없습니다. 다시 찾아 주세요.', 'The assignee changed or is unavailable. Search again.');
    if (error === 'OPTION_IN_USE')
      return label(
        '사용 중인 선택지입니다. 보관함과 휴지통을 포함해 모든 행에서 이 값을 지운 뒤 삭제해 주세요.',
        'Clear this option in every row, including archived and trashed rows, before deleting it.',
      );
    if (error === 'PROPERTY_PROTECTED')
      return label(
        '잠금·보관·휴지통 상태의 행에 값이 있습니다. 해당 행을 복원하거나 잠금을 해제해 주세요.',
        'Restore or unlock the affected rows before deleting this property.',
      );
    if (error === 'NAME_CONFLICT') return label('이미 있는 속성 이름입니다.', 'Name already used.');
    if (error === 'INVALID_TASK_LINK')
      return label('선행 작업이 끝난 다음 날부터 시작할 수 있습니다. 날짜 범위도 확인해 주세요.',
        'Start after all predecessors finish. Check the date range as well.');
    if (error === 'INVALID_PROPERTY')
      return label('속성 이름과 입력값을 확인해 주세요.', 'Check the property name and value.');
    return label('최신 내용을 불러온 뒤 다시 시도해 주세요.', 'Wait for updates and try again.');
  };
  const local = { name: String(draft), options };
  const merged = stale && target.mode === 'manage' && selectable
    ? mergeDefinition(original, local, definition, true)
    : undefined;
  function keepDraft(preferLocal: boolean) {
    if (kind === 'button') {
      if (prop) edit(prop.name);
      setButton(prop && prop.button || { fieldId: '', argument: '', paused: false });
    } else if (calculating && prop) {
      edit(prop.name);
      setCalculation({ expression: prop.expression ?? '', inputIds: prop.inputIds ?? [] });
    } else if (relation && cell) select(originalIds);
    else if (relation && prop) {
      edit(prop.name);
      setInverse(prop.inverseName ?? '');
    } else if (assigning) edit('');
    else if (Array.isArray(draft)) {
      edit(draft.filter((id) => current.some((o) => o.id === id)));
    } else if (merged) {
      const result = preferLocal ? merged : mergeDefinition(original, local, definition, false);
      edit(result.name);
      update(result.options);
      remember(definition);
    }
    review(view.headSeq);
    fail('');
    confirmDelete(false);
  }
  const latest = relation
    ? cell
      ? view.pages.filter(p => p.rowId && originalIds.includes(p.rowId)).map(p => p.title).join(', ') || label('비어 있음', 'Empty')
      : prop && [prop.name, prop.inverseName].join(' ↔ ')
    : cell
    ? assigning && value === '지정 불가'
      ? label('지정 불가', 'Unavailable')
      : Array.isArray(value)
      ? current.filter((o) => value.includes(o.id)).map((o) => o.name).join(', ')
      : typeof value === 'boolean'
      ? value
        ? label('선택됨', 'Checked')
        : label('해제됨', 'Unchecked')
      : value === undefined ? label('비어 있음', 'Empty') : displayField(kind, value)
    : prop && [
        prop.name,
        ...current.map((o) => o.stage ? o.name + ' (' + stages[o.stage] + ')' : o.name),
      ].join(' · ');
  return createPortal(
    <Modal title={title} close={() => !saving && close()}>
      <form
        className="page-form db-form doc-property-detail"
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
                  onChange={(e) => {
                    const next = e.target.value as PropertyKind;
                    choose(next);
                    setCalculation({ expression: next === 'rollup' ? 'count' : '', inputIds: [] });
                    update(next === 'status' ? [
                      { name: label('시작 전', 'Not started'), stage: 'todo' },
                      { name: label('진행 중', 'In progress'), stage: 'inProgress' },
                      { name: label('완료', 'Done'), stage: 'done' },
                    ] : next === 'select' || next === 'multiSelect' ? [{ name: '' }] : []);
                  }}
                >
                  <option value="text">{label('텍스트', 'Text')}</option>
                  <option value="number">{label('숫자', 'Number')}</option>
                  <option value="checkbox">{label('체크박스', 'Checkbox')}</option>
                  <option value="select">{label('단일 선택', 'Single select')}</option>
                  <option value="multiSelect">{label('다중 선택', 'Multi-select')}</option>
                  <option value="status">{label('상태', 'Status')}</option>
                  <option value="date">{label('날짜', 'Date')}</option>
                  <option value="dateRange">{label('기간', 'Date range')}</option>
                  <option value="url">URL</option>
                  <option value="email">{label('이메일', 'Email')}</option>
                  <option value="phone">{label('전화번호', 'Phone')}</option>
                  <option value="location">{label('위치', 'Location')}</option>
                  <option value="place">{label('장소', 'Place')}</option>
                  <option value="verification">{label('검증', 'Verification')}</option>
                  <option value="button">{label('버튼', 'Button')}</option>
                  <option value="formula">{label('수식', 'Formula')}</option>
                  <option value="rollup">{label('롤업', 'Rollup')}</option>
                  <option value="relation">{label('양방향 관계', 'Two-way relation')}</option>
                  <option value="file">{label('첨부', 'File')}</option>
                  <option value="assignee">{label('담당자', 'Assignee')}</option>
                  <optgroup label={label('읽기 전용', 'Read only')}>
                    {Object.entries(rowRecords).map(([id, [ko, en]]) =>
                      <option key={id} value={id}>{label(ko, en)}</option>,
                    )}
                  </optgroup>
                </select>
              </label>
            )}
            {deleting && prop ? (
              <p>
                {kind === 'button' ? label('버튼과 모든 행의 실행 기록을 삭제합니다. 이미 변경한 값과 생성한 행은 남습니다.',
                  'Delete this button and its history? Existing changes and rows will remain.') : calculating ? label(
                  '‘' + prop.name + '’ 속성과 계산 결과를 삭제합니다. 이 속성을 참조하는 계산에는 참조 오류가 표시됩니다.',
                  'Delete this property and its results? Calculations using it will show a missing reference.',
                ) : relation ? label(
                  '‘' + prop.name + '’과 ‘' + prop.inverseName + '’ 속성 및 양쪽의 모든 연결을 삭제합니다. 행과 본문은 남습니다. 실행 취소할 수 없습니다.',
                  'Remove both properties and all their links? Rows and content will remain. This cannot be undone.',
                ) : kind === 'date' || kind === 'dateRange' ? label(
                  '‘' + prop.name + '’ 속성과 모든 행의 해당 값, 이 열에 연동된 선행 관계를 삭제합니다. 실행 취소할 수 없습니다.',
                  'Deleting “' + prop.name + '” removes its values and linked dependencies. This cannot be undone.',
                ) : kind in rowRecords ? label(
                  '‘' + prop.name + '’ 속성을 삭제합니다. 이 유형을 다시 추가하면 같은 행 기록을 볼 수 있습니다.',
                  'Remove “' + prop.name + '”? You can add this type again to see the same records.',
                ) : label(
                  '‘' + prop.name + '’ 속성과 모든 행의 해당 값이 삭제됩니다. 실행 취소할 수 없습니다.',
                  'Deleting “' + prop.name + '” removes its values from every row. This cannot be undone.',
                )}
              </p>
            ) : (
              <>
                {row && <strong>{row.title}</strong>}
                {row && prop && (kind === 'date' || kind === 'dateRange') &&
                  <ScheduleRule rows={rows} row={row} field={prop.id} />}
                {relation && cell && prop ? (
                  !stale && !locked && <RelationPicker property={prop} pages={view.pages} selected={selection}
                    update={ids => { select(ids); fail(''); }} disabled={blocked} />
                ) : assigning && prop ? (
                  <>
                    <strong>{prop.name}</strong>
                    {!stale && !locked && (
                      <>
                        <div>{label('현재 담당자', 'Current assignee')} · {latest}</div>
                        <AssigneePicker key={searchVersion} view={view} rowId={target.rowId}
                          propertyId={target.propertyId} selected={String(draft)} disabled={blocked}
                          choose={(choice) => { edit(choice); fail(''); }} />
                      </>
                    )}
                  </>
                ) : cell && prop && Array.isArray(draft) ? (
                  <OptionPicker
                    property={prop}
                    selected={draft}
                    disabled={saving || Boolean(locked)}
                    update={edit}
                  />
                ) : locating && prop ? (
                  <>
                    <strong>{prop.name}</strong>
                    {kind === 'place' && <small>{label('장소명만 저장해도 됩니다.', 'Coordinates are optional.')}</small>}
                    {(['name', 'latitude', 'longitude'] as const).map((field) => {
                      if (field === 'name' && kind !== 'place') return null;
                      const title = field === 'name' ? label('장소명', 'Place name')
                        : field === 'latitude' ? label('위도', 'Latitude') : label('경도', 'Longitude');
                      return (
                        <label key={field}>
                          {title}
                          <input
                            autoFocus={field === (kind === 'place' ? 'name' : 'latitude')}
                            autoComplete="off" spellCheck={false} disabled={saving || Boolean(locked)}
                            required={field === 'name' || kind === 'location'}
                            placeholder={field === 'name' ? undefined : field === 'latitude' ? '-90 ~ 90' : '-180 ~ 180'}
                            value={point[field]}
                            onChange={(e) => {
                              setPoint({ ...point, [field]: e.target.value });
                              markChanged(true);
                              fail('');
                            }}
                          />
                        </label>
                      );
                    })}
                  </>
                ) : cell && prop && kind === 'dateRange' ? (
                  <>
                    <strong>{prop.name}</strong>
                    <label>
                      {label('시작일', 'Start date')}
                      <input autoFocus type="date" min="0001-01-01" max="9999-12-31" required
                        disabled={saving} value={start} onChange={(e) => changeInput(e.target.value + '/' + end)} />
                    </label>
                    <label>
                      {label('종료일', 'End date')}
                      <input type="date" min={start || '0001-01-01'} max="9999-12-31" required
                        disabled={saving} value={end} onChange={(e) => changeInput(start + '/' + e.target.value)} />
                    </label>
                  </>
                ) : (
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
                        type={cell && kind === 'date' ? 'date' : 'text'}
                        min={cell && kind === 'date' ? '0001-01-01' : undefined}
                        max={cell && kind === 'date' ? '9999-12-31' : undefined}
                        inputMode={inputMode}
                        autoComplete={contact ? 'off' : undefined}
                        autoCapitalize={contact ? 'none' : undefined}
                        spellCheck={contact ? false : undefined}
                        maxLength={!cell ? 80 : kind === 'number' ? 128 : contact ? undefined : 2048}
                        value={draft}
                        onChange={(e) => changeInput(e.target.value)}
                      />
                    )}
                  </label>
                )}
                {kind === 'button' && !restricted && !stale && titleId && (
                  <ButtonEditor properties={properties} titleId={titleId} draft={button} disabled={saving} update={setButton} />
                )}
                {kind === 'verification' && <small>{label('행마다 검증할 때 직접 만료일을 선택합니다. 한국시간(KST)을 적용합니다.',
                  'Choose an expiry date in Korea Standard Time (KST) when verifying each row.')}</small>}
                {calculating && !restricted && !stale && (
                  <CalculationEditor properties={properties} rollup={kind === 'rollup'} draft={calculation} disabled={saving}
                    update={next => { setCalculation(next); fail(''); }} />
                )}
                {relation && !cell && (
                  <>
                    {target.mode === 'create' ? (
                      <label>
                        {label('관계를 맺을 표', 'Related table')}
                        <select required disabled={saving} value={targetId} onChange={e => setTarget(e.target.value)}>
                          <option value="">{label('다른 표 선택', 'Choose another table')}</option>
                          {targets.map((t, i) => <option key={t.id} value={t.sourceId}>{i + 1} · {t.title}</option>)}
                        </select>
                        {!targets.length && <small>{label('이 문서에 구조를 편집할 수 있는 다른 표가 필요합니다.', 'Add another editable table to this document.')}</small>}
                      </label>
                    ) : targetTable && <strong>{targetTable.title}</strong>}
                    <label>
                      {label('반대편 속성 이름', 'Inverse property name')}
                      <input required maxLength={80} disabled={saving} value={inverseName}
                        onChange={e => { setInverse(e.target.value); fail(''); }} />
                    </label>
                    <small>{label('어느 표에서든 행을 연결하거나 해제하면 양쪽에 함께 반영됩니다.', 'Link or unlink rows from either table to update both.')}</small>
                  </>
                )}
                {!cell && kind in rowRecords && (
                  <p>{label(
                    '행 기록에서 자동으로 표시합니다. 이 속성을 삭제해도 행 기록은 남습니다.',
                    'Shown automatically from row history. Removing this property keeps the history.',
                  )}</p>
                )}
                {!cell && selectable && (
                  <OptionEditor items={options} status={kind === 'status'} disabled={saving}
                    update={(next) => { update(next); fail(''); }} />
                )}
                {duplicate && (
                  <p role="alert">{label('선택지 이름이 중복됩니다.', 'Option names must be unique.')}</p>
                )}
                {inputError && <p role="alert">{inputError}</p>}
              </>
            )}
            {relationBlocked ? (
              <p role="alert">{label('상대 표의 편집 권한과 잠금을 확인해 주세요.', 'Check permissions and locks on the related table.')}</p>
            ) : locked ? (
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
                  {assigning && label(' 담당자를 다시 선택해 주세요.', ' Select an assignee again.')}
                  {!assigning && !separateLatest && latest && label(' 현재 내용은 ', ' Current content is ') + latest}
                  {merged?.conflict && label(
                    ' 같은 항목을 수정했습니다. 내 변경을 적용하면 상대가 삭제한 항목은 새 선택지로 추가됩니다.',
                    ' Both editors changed the same item. Keeping your edits restores deleted items as new options.',
                  )}
                </p>
                {separateLatest && latest && (
                  <label>
                    {label('현재 저장된 값', 'Currently saved value')}
                    <input readOnly value={latest} />
                  </label>
                )}
                <button
                  type="button"
                  className="drive-btn"
                  disabled={!ready || saving}
                  onClick={() => keepDraft(true)}
                >
                  {kind === 'button' ? label('최신 설정으로 다시 편집', 'Edit latest settings') :
                    calculating && target.mode === 'manage' ? label('최신 계산으로 다시 편집', 'Edit latest calculation') :
                    relation && target.mode === 'manage' ? label('최신 속성 이름으로 다시 편집', 'Edit latest names') :
                    assigning || (relation && cell) ? label('최신 내용 확인 후 다시 선택', 'Review and select again') : merged?.conflict
                    ? label('충돌한 항목에 내 변경 적용', 'Use my changes for conflicts')
                    : label('최신 내용 확인 후 입력 유지', 'Keep draft after review')}
                </button>
                {merged?.conflict && (
                  <button
                    type="button"
                    className="drive-btn"
                    disabled={!ready || saving}
                    onClick={() => keepDraft(false)}
                  >
                    {label('충돌한 항목에 최신 변경 적용', 'Use latest changes for conflicts')}
                  </button>
                )}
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
              {cell && !relation && value !== undefined && (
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
                disabled={blocked || (!deleting && invalidDraft)}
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
