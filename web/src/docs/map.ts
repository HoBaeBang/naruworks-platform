export type Point = { lat: number; lon: number };
export type Frame = { width: number; height: number };
export type Camera = Point & { scale: number };
export const maxScale = 2048;
export const minScale = ({ width, height }: Frame) => Math.min((width - 52) / 360, (height - 52) / 180);
export const wrap = (lon: number) => lon - 360 * Math.floor((lon + 180) / 360);

// 정거원통도법. 날짜변경선 양쪽도 같은 지도로 보이도록 경도 사이의 가장 큰 빈 구간을 제외한다.
export function fit(points: Point[], frame: Frame): Camera {
  if (!points.length) return { lat: 0, lon: 0, scale: minScale(frame) };
  const longitudes = points.map(p => wrap(p.lon)).sort((a, b) => a - b);
  let south = 90, north = -90, start = 0, gap = -1;
  longitudes.forEach((lon, i) => {
    const next = longitudes[i + 1] ?? longitudes[0] + 360;
    if (next - lon > gap) {
      start = next;
      gap = next - lon;
    }
    south = Math.min(south, points[i].lat);
    north = Math.max(north, points[i].lat);
  });
  const span = Math.max(0, 360 - gap);
  const scale = Math.min(96, (frame.width - 52) / span, (frame.height - 52) / (north - south));
  return { lat: (south + north) / 2, lon: wrap(start + span / 2), scale };
}

export function pan(camera: Camera, x: number, y: number): Camera {
  return { ...camera, lon: wrap(camera.lon + x / camera.scale),
    lat: Math.max(-90, Math.min(90, camera.lat - y / camera.scale)) };
}

export function clusters<T extends Point>(pins: T[], camera: Camera, frame: Frame) {
  const result: { x: number; y: number; pins: T[] }[] = [];
  for (const point of pins) {
    const x = frame.width / 2 + wrap(point.lon - camera.lon) * camera.scale;
    const y = frame.height / 2 - (point.lat - camera.lat) * camera.scale;
    if (x < 18 || y < 18 || x > frame.width - 18 || y > frame.height - 18) continue;
    const near = result.find(c => Math.abs(x - c.x) < 40 && Math.abs(y - c.y) < 40);
    if (near) near.pins.push(point);
    else result.push({ x, y, pins: [point] });
  }
  return result;
}
