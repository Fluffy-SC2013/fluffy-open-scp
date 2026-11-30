import * as THREE from "three";
import { sceneToMap } from "./map-coordinates";

/** Project an off-terrain route click onto the map plane, then its nearest edge. */
export function routeBoundaryPoint(
  ray: THREE.Ray,
  origin: [number, number],
  span: number,
  height: number,
): [number, number] | null {
  const hit = ray.intersectPlane(
    new THREE.Plane(new THREE.Vector3(0, 1, 0), -height),
    new THREE.Vector3(),
  );
  if (!hit || !(span > 0)) return null;
  const p = sceneToMap(hit);
  const x = Math.max(origin[0], Math.min(origin[0] + span, p.x));
  const y = Math.max(origin[1], Math.min(origin[1] + span, p.y));
  if (x !== p.x || y !== p.y) return [x, y];
  // A miss inside the projected square can occur above a valley. Still choose an edge.
  const distances = [
    x - origin[0],
    origin[0] + span - x,
    y - origin[1],
    origin[1] + span - y,
  ];
  const edge = distances.indexOf(Math.min(...distances));
  return edge < 2
    ? [origin[0] + (edge === 1 ? span : 0), y]
    : [x, origin[1] + (edge === 3 ? span : 0)];
}
