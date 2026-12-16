import { expect, test } from '@playwright/test';
import { clusters, fit, pan, wrap } from '../../src/docs/map';

const frame = { width: 320, height: 300 };

test('날짜변경선을 짧은 쪽으로 맞추고 같은 지점과 경계의 행을 보존한다', () => {
  const points = [179, -179, 180, -180].map(lon => ({ lat: 0, lon }));
  const camera = fit(points, frame);
  expect(camera.lon).toBe(-180);
  expect(clusters(points, camera, frame).map(c => c.pins.length)).toEqual([1, 1, 2]);
  expect(wrap(-540)).toBe(-180);
  expect(pan(camera, -camera.scale, 0).lon).toBe(179);
});

test('극점과 영점, 빈 지도와 겹친 위치도 유한한 배율을 유지한다', () => {
  const north = { lat: 90, lon: 180 };
  const south = { lat: -90, lon: -180 };
  const origin = { lat: 0, lon: 0 };
  for (const points of [[], [origin], [north, north], [south, origin, north]]) {
    const camera = fit(points, frame);
    expect(Number.isFinite(camera.scale)).toBeTruthy();
    expect(clusters(points, camera, frame).flatMap(c => c.pins)).toEqual(points);
    expect(pan(camera, 0, -99999).lat).toBe(90);
    expect(pan(camera, 0, 99999).lat).toBe(-90);
  }
});
