import type { EditorRoute } from "@/components/map/map-editor-routes";
import type { MapCity } from "./mapProject";

type Point = [number, number, number];
export interface HighwayExit {
  routeId: string;
  cityUid: string;
  fraction: number;
  side: "left" | "right";
}

function segments(vertices: Point[]) {
  let total = 0;
  const pieces = vertices.slice(1).flatMap((end, i) => {
    const start = vertices[i]!;
    const dx = end[0] - start[0],
      dy = end[1] - start[1];
    const length = Math.hypot(dx, dy);
    if (!length) return [];
    const offset = total;
    total += length;
    return [{ start, end, dx, dy, length, offset }];
  });
  return { pieces, total };
}

export function nearestFraction(vertices: Point[], x: number, y: number) {
  const { pieces, total } = segments(vertices);
  let nearest = Infinity,
    fraction: number | undefined;
  for (const { start, dx, dy, length, offset } of pieces) {
    const t = Math.max(
      0,
      Math.min(
        1,
        ((x - start[0]) * dx + (y - start[1]) * dy) / (length * length),
      ),
    );
    const distance = Math.hypot(x - start[0] - t * dx, y - start[1] - t * dy);
    if (distance < nearest) {
      nearest = distance;
      fraction = (offset + t * length) / total;
    }
  }
  return fraction;
}

export function exitPreviews(
  routes: EditorRoute[],
  exits: HighwayExit[],
  cities: MapCity[],
): EditorRoute[] {
  return exits.flatMap((exit, index) => {
    const route = routes.find((r) => r.id === exit.routeId);
    if (!route) return [];
    const { pieces, total } = segments(route.vertices);
    const at = total * exit.fraction;
    const p = pieces.find((s) => s.offset + s.length >= at);
    if (!p) return [];
    const sample = (d: number): Point => {
      const segment =
        pieces.find((s) => s.offset + s.length >= d) ??
        pieces[pieces.length - 1]!;
      const t = Math.min(1, Math.max(0, (d - segment.offset) / segment.length));
      return segment.start.map(
        (v, i) => v + t * (segment.end[i]! - v),
      ) as Point;
    };
    const center = sample(at),
      a = sample(at - 128),
      b = sample(at + 128);
    const width = Math.hypot(b[0] - a[0], b[1] - a[1]);
    const dx = width ? (b[0] - a[0]) / width : p.dx / p.length;
    const dy = width ? (b[1] - a[1]) / width : p.dy / p.length;
    const sign = exit.side === "left" ? 1 : -1;
    const point = (forward: number, lateral: number): Point => [
      center[0] + dx * forward - dy * lateral * sign,
      center[1] + dy * forward + dx * lateral * sign,
      center[2],
    ];
    const city = cities.find((c) => c.uid === exit.cityUid);
    const mouth = point(0, 128);
    let near = 0,
      far = Infinity;
    if (city) {
      for (const [offset, half, dir] of [
        [city.x - mouth[0], (city.width ?? city.size) / 2, -dy * sign],
        [city.y - mouth[1], (city.height ?? city.size) / 2, dx * sign],
      ] as const) {
        if (Math.abs(dir) < 1e-6) {
          if (Math.abs(offset) > half) far = -Infinity;
        } else {
          const a = (offset - half) / dir,
            b = (offset + half) / dir;
          near = Math.max(near, Math.min(a, b));
          far = Math.min(far, Math.max(a, b));
        }
      }
    }
    const run = near > 0 ? near + 122 : 154;
    const tip = 128 + (city && run <= far ? run : 0);
    return [
      {
        id: `exit-${index}`,
        kind: "exit",
        controls: [],
        junction: {
          routeId: route.id,
          center,
          axis: [dx, dy] as [number, number],
          position: point(0, 88),
          rotation: [
            -dx * sign,
            -dy * sign,
            0,
            dy * sign,
            -dx * sign,
            0,
            0,
            0,
            1,
          ],
          mouth,
          end: point(0, tip),
        },
        vertices: [
          point(-128, 0),
          point(128, 0),
          point(0, 0),
          point(0, tip),
          point(-24, tip - 30),
          point(0, tip),
          point(24, tip - 30),
        ],
      },
    ];
  });
}
