import { useLayoutEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Crosshair, Focus, MapPin, Minus, Pencil, Plus, Scan, X } from 'lucide-react';
import type { Page, PageControls, Property } from './editor';
import { type GroupedRows } from './tableGroups';
import { displayField, fieldError, readLocation } from './propertyFields';
import { ColorMark, SummaryContent } from './TableSummary';
import { sourceActive } from './SourceLinks';
import { type Camera, clusters, fit, maxScale, minScale, pan } from './map';
import land from './land.path?raw';
import './map.css';

type Props = GroupedRows & {
  documentId: string; source: Page; basis: Property; view: PageControls; ready: boolean;
  edit: (rowId: string, coordinates?: { latitude: string; longitude: string }) => void;
};

function entry(row: Page, basis: Property, number: number) {
  const raw = row.values?.[basis.id];
  const value = typeof raw === 'string' ? raw : '';
  const { latitude, longitude } = readLocation(basis.kind, value);
  const point = latitude && longitude && !fieldError(basis.kind, value, () => 'invalid')
    ? { lat: Number(latitude), lon: Number(longitude) } : undefined;
  return { row, number, point, value: displayField(basis.kind, value) };
}

export default function MapView({ documentId, source, basis, view, ready, groups, overall, highlights, edit }: Props) {
  const en = useTranslation().i18n.language === 'en';
  const stage = useRef<HTMLDivElement>(null);
  const detail = useRef<HTMLDivElement>(null);
  const [frame, resize] = useState({ width: 320, height: 320 });
  const [manual, move] = useState<Camera>();
  const [chosen, select] = useState<string>();
  const drag = useRef<{ x: number; y: number; camera: Camera } | undefined>(undefined);
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([{ contentRect: { width, height } }]) => {
      if (width >= 60 && height >= 60) resize({ width, height });
    });
    observer.observe(stage.current!);
    return () => observer.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (chosen) detail.current?.focus();
  }, [chosen]);

  let count = 0;
  const sections = groups.map(group => ({ ...group, items: group.rows.map(row => entry(row, basis, ++count)) }));
  const pins = sections.flatMap(section => section.items.flatMap(item => item.point ? [{ ...item.point, item }] : []));
  const min = minScale(frame);
  const camera = manual ? { ...manual, scale: Math.max(min, manual.scale) } : fit(pins, frame);
  const { scale, lat, lon } = camera;
  const { width, height } = frame;
  const sets = clusters(pins, camera, frame);
  const active = sets.find(c => c.pins.some(p => p.item.row.id === chosen));
  const center = { latitude: lat.toFixed(6), longitude: lon.toFixed(6) };
  const zoom = (by: number) => move({ ...camera, scale: Math.min(maxScale, Math.max(min, scale * by)) });
  const allowed = view.canEdit && !basis.readOnly && sourceActive(source, view.pages);
  const dx = Math.min(width / 2, 180 * scale);
  const step = [0.01, 0.05, 0.1, 0.5, 1, 2, 5, 10, 15, 30, 60].find(n => n * scale >= 48) ?? 60;
  const itemRow = ({ row, number, point, value }: ReturnType<typeof entry>, selected = false) => {
    const highlight = highlights.get(row.id);
    const writable = allowed && !row.rowReadOnly && row.state === 'active';
    const prefix = row.title + ' · ';
    return <div className="db-map-row" key={row.id} data-tone={highlight?.color}>
      {point && !selected ? <button className="db-map-locate" aria-label={prefix + (en ? 'Locate pin' : '핀 찾기')}
        onClick={() => {
          move({ ...point, scale: Math.max(scale, 64) });
          select(row.id);
          stage.current?.scrollIntoView({ block: 'center' });
        }}><Focus size={16} aria-hidden />{number}</button> : <b>{point ? number : '–'}</b>}
      <div>
        <a data-page-link="" href={'/docs/' + documentId + '/pages/' + row.id}>{row.title}</a>
        {!writable && <small> · {en ? 'Read only' : '읽기 전용'}</small>}
        {highlight && <ColorMark highlight={highlight} />}
        <div>{value}{!point && (value ? ' · ' : '')}{!point && (en ? 'No coordinates' : '좌표 없음')}</div>
      </div>
      {writable && <div className="db-map-actions">
        <button disabled={!ready} aria-label={prefix + (en ? 'Edit location' : '위치 편집')}
          title={en ? 'Edit location' : '위치 편집'} onClick={() => edit(row.rowId!)}><Pencil size={16} aria-hidden /></button>
        <button disabled={!ready} aria-label={prefix + (en ? 'Pin at center' : '중심에 핀 지정')}
          title={en ? 'Pin at center' : '중심에 핀 지정'} onClick={() => edit(row.rowId!, center)}>
          <MapPin size={16} aria-hidden />{en ? 'At center' : '중심에 지정'}
        </button>
      </div>}
    </div>;
  };

  return <section className="db-map" aria-label={en ? 'Map' : '지도'}>
    <div className="db-map-tools">
      <strong aria-live="polite">{en ? 'Pinned' : '핀'} {pins.length} · {en ? 'Unpinned' : '미지정'} {count - pins.length}</strong>
      <button aria-label={en ? 'Zoom out' : '축소'} disabled={scale <= min} onClick={() => zoom(0.5)}><Minus size={18} aria-hidden /></button>
      <button aria-label={en ? 'Zoom in' : '확대'} disabled={scale >= maxScale} onClick={() => zoom(2)}><Plus size={18} aria-hidden /></button>
      <button onClick={() => { move(undefined); select(undefined); }}><Scan size={16} aria-hidden />{en ? 'Fit pins' : '전체 맞춤'}</button>
    </div>
    <div className="db-map-stage" ref={stage} tabIndex={0} role="group"
      aria-label={en ? 'Move with arrows, zoom with + and −, fit with Home' : '방향키로 이동, +와 −로 확대·축소, Home으로 전체 맞춤'}
      onKeyDown={e => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        const offset = e.shiftKey ? 8 : 56;
        switch (e.key) {
          case 'ArrowLeft': move(pan(camera, -offset, 0)); break;
          case 'ArrowRight': move(pan(camera, offset, 0)); break;
          case 'ArrowUp': move(pan(camera, 0, -offset)); break;
          case 'ArrowDown': move(pan(camera, 0, offset)); break;
          case '=': case '+': zoom(2); break;
          case '-': zoom(0.5); break;
          case 'Home': move(undefined); break;
          default: return;
        }
        e.preventDefault();
        e.stopPropagation();
      }}
      onPointerDown={e => {
        if (e.button !== 0 || !e.isPrimary || e.target !== e.currentTarget) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x: e.clientX, y: e.clientY, camera };
      }}
      onPointerMove={e => {
        const from = drag.current;
        if (from && e.currentTarget.hasPointerCapture(e.pointerId)) {
          move(pan(from.camera, from.x - e.clientX, from.y - e.clientY));
        }
      }}
      onPointerUp={e => {
        const from = drag.current;
        if (!from || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
        if (Math.hypot(e.clientX - from.x, e.clientY - from.y) < 4) {
          const rect = e.currentTarget.getBoundingClientRect();
          move(pan(from.camera, e.clientX - rect.left - width / 2, e.clientY - rect.top - height / 2));
        }
      }}
      onLostPointerCapture={() => { drag.current = undefined; }}>
      <svg aria-hidden width={2 * dx} height={height} viewBox={[(lon - dx / scale) * 100, (-lat - height / 2 / scale) * 100,
        200 * dx / scale, 100 * height / scale].join(' ')}>
        {/* Natural Earth 50m Land, 경도와 위도를 0.01도 단위로 변환한 해안선 */}
        {[-540, -180, 180].map(x => <path key={x} transform={'translate(' + x * 100 + ' -9000)'} d={land} />)}
      </svg>
      <div className="db-map-grid" style={{ backgroundSize: step * scale + 'px ' + step * scale + 'px',
        backgroundPosition: (width / 2 - lon * scale) + 'px ' + (height / 2 + lat * scale) + 'px' }} />
      <Crosshair size={24} className="db-map-center" aria-hidden />
      {sets.map(c => {
        const { row, number } = c.pins[0].item;
        const many = c.pins.length > 1;
        const title = many ? (en ? 'Pins' : '핀 묶음') + ' · ' + c.pins.length : (en ? 'Pin ' : '핀 ') + number + ' · ' + row.title;
        return <button key={row.id} aria-label={title} title={title} aria-pressed={c === active}
          className="db-map-pin" style={{ left: c.x, top: c.y }} onClick={() => select(row.id)}>
          {many ? '×' + c.pins.length : number}
        </button>;
      })}
    </div>
    <div className="db-map-key"><span>{en ? 'Center' : '중심'} {center.latitude}, {center.longitude}</span>
      <span>{step}° · Natural Earth</span></div>
    {active && <div className="db-map-detail" ref={detail} tabIndex={-1}>
      <div className="db-map-tools"><strong>{en ? 'Selected pins' : '선택한 핀'} · {active.pins.length}</strong>
        <button aria-label={en ? 'Close pins' : '핀 닫기'} onClick={() => { select(undefined); stage.current?.focus(); }}>
          <X size={18} aria-hidden /></button></div>
      {active.pins.map(pin => itemRow(pin.item, true))}
    </div>}
    <p>{en ? 'Tap to center or drag to move. Coastlines are approximate.' : '누른 지점으로 중심이 이동합니다. 끌어서 이동할 수도 있습니다. 해안선은 실제와 다를 수 있습니다.'}</p>
    {!pins.length && <p role="status">{!count ? (en ? 'No matching rows.' : '해당하는 행이 없습니다.')
      : en ? 'No rows with coordinates.' : '좌표가 있는 행이 없습니다.'}</p>}
    {sections.map(group => <div key={group.key}>
      {group.summary && <SummaryContent summary={group.summary} />}
      {group.items.map(item => itemRow(item))}
    </div>)}
    {overall && <SummaryContent summary={overall} />}
  </section>;
}
