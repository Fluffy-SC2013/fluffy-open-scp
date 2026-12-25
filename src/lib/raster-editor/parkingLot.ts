import type { Rect } from "./document";
import type { GroundInput } from "./autoGround";

export type Entrance = "none" | "start" | "end";
export type ParkingEdge = "both" | "near" | "far" | "corner";
interface Layout {
  rect: Rect;
  vertical: boolean;
  length: number;
  depth: number;
  pitch: number;
  bay: number;
  road: number;
  first: number;
  second: number;
  turnBay: number;
  turnPitch: number;
  capacity: number;
  u: number;
  v: number;
}

// Largest usable rectangle inside a selection. A histogram stack visits each pixel twice.
function vacant(rect: Rect, input: GroundInput, taken: Uint8Array, sx: number, sy: number) {
  const { width, height, direction } = input;
  const x = Math.max(0, rect.x), y = Math.max(0, rect.y);
  const right = Math.min(width, rect.x + rect.w), bottom = Math.min(height, rect.y + rect.h);
  if (right <= x || bottom <= y) return null;
  const heights = new Int32Array(right-x+1), stack = new Int32Array(right-x+1);
  let best: Layout | null = null;
  let area = 0;
  function consider(left: number, top: number, w: number, h: number) {
    if (w*h <= area) return;
    const vertical = direction === "vertical" || (direction === "auto" && h/sy > w/sx);
    const [length, depth, u, v] = vertical ? [h,w,sy,sx] : [w,h,sx,sy];
    const road = Math.ceil(Math.max(3, Math.min(8, input.driveWidth || 6))*v);
    const parallel = depth < Math.ceil(5*v) + road;
    const bay = Math.ceil((parallel ? 2.5 : 5)*v);
    const pitch = Math.max(2, Math.ceil((parallel ? 6 : 2.5)*u));
    const aisle = Math.min(road, depth - bay);
    if (aisle < Math.ceil(3*v) || length < pitch) return;
    const edge = input.parkingEdge ?? "both";
    const turnBay = Math.ceil(5*u), turnPitch = Math.max(2, Math.ceil(2.5*v));
    const turn = edge === "corner" && !parallel && length >= turnBay + Math.max(pitch, Math.ceil(aisle*u/v))
      && depth >= bay + turnPitch;
    const first = Math.floor((length - (turn ? turnBay : 0))/pitch);
    const second = turn ? Math.floor((depth - bay)/turnPitch)
      : edge === "both" && depth >= 2*bay + road ? first : 0;
    area = w*h;
    best = { rect:{ x:left, y:top, w, h }, vertical, length, depth, u, v, road:aisle,
      pitch, bay, first, second, turnBay, turnPitch, capacity:first+second };
  }
  for (let row=y; row<bottom; row++) {
    let n = 0;
    for (let j=0; j<=right-x; j++) {
      heights[j] = j === right-x || taken[row*width+x+j] ? 0 : heights[j]+1;
      while (n && heights[stack[n-1]] > heights[j]) {
        const h = heights[stack[--n]];
        const left = n ? stack[n-1]+1 : 0;
        consider(x+left, row-h+1, j-left, h);
      }
      if (n && heights[stack[n-1]] === heights[j]) n--;
      stack[n++] = j;
    }
  }
  return best as Layout | null;
}

export function parkingLot(input: GroundInput, blocked: Uint8Array | null) {
  const { width, height, size, regions, entrance = "none" } = input;
  const sx = width/size[0], sy = height/size[1];
  const taken = blocked?.slice() ?? new Uint8Array(width*height);
  const labels = new Uint8Array(width*height);
  const sites: Layout[] = [];
  let painted = 0, blockedDrives = 0, stalls = 0, capacity = 0;
  function pave(rect: Rect) {
    for (let y=rect.y; y<rect.y+rect.h; y++) {
      const i = y*width+rect.x;
      taken.fill(1, i, i+rect.w);
      labels.fill(1, i, i+rect.w);
    }
    painted += rect.w*rect.h;
  }
  for (const region of regions) {
    const site = vacant(region, input, taken, sx, sy);
    if (!site) continue;
    pave(site.rect);
    sites.push(site);
    capacity += site.capacity;
  }
  let remaining = Math.min(capacity, Math.max(0, Math.floor(input.maxStalls ?? capacity)));
  let available = capacity;
  for (const site of sites) {
    const { rect, length, depth, vertical, pitch, road, bay, first, second, turnBay, turnPitch, u, v } = site;
    const quota = Math.round(remaining * site.capacity / available);
    remaining -= quota;
    available -= site.capacity;
    stalls += quota;
    const at = (a: number,b: number) => vertical ? (rect.y+a)*width+rect.x+b : (rect.y+b)*width+rect.x+a;
    const end = Math.max(1, Math.round(0.15*v));
    const turn = input.parkingEdge === "corner";
    const far = input.parkingEdge === "far";
    const reverse = entrance === "end";
    const count = Math.min(first, Math.max(quota-second, Math.ceil(quota/2)));
    // Measure from the curb inward. The perpendicular row owns the shared corner setback.
    function stripe(n:number, step:number, reach:number, along:number, across:number,
      point:(x:number,y:number)=>number) {
      const line = Math.max(1, Math.round(0.15*along));
      const back = Math.max(1, Math.round(0.15*across));
      for(let d=0; d<reach; d++) for(let a=0; a<n*step; a++) {
        if(d<back || a%step<line || a>=n*step-line) labels[point(a,d)] = 2;
      }
    }
    const axis = (a:number) => reverse ? length-1-a : a;
    const start = turn && second ? length - turnBay - count*pitch : 0;
    stripe(count,pitch,bay,u,v,(a,d)=>at(axis(start+a),far ? depth-1-d : d));
    if (turn) stripe(quota-count,turnPitch,turnBay,v,u,(a,d)=>at(axis(length-1-d),bay+a));
    else stripe(quota-count,pitch,bay,u,v,(a,d)=>at(axis(a),depth-1-d));
    if (entrance === "none") continue;
    // Keep the approach on the same axis as the aisle. Stop before any occupied ground.
    const from = entrance === "start";
    const origin = vertical ? rect.y : rect.x;
    const dist = from ? origin : (vertical ? height : width) - origin - length;
    const lane = far ? depth-bay-road : bay;
    const a0 = from ? -dist : length;
    let clear = true;
    check: for (let a=a0; a<a0+dist; a++) {
      for (let b=lane; b<lane+road; b++) if (taken[at(a,b)]) { clear=false; break check; }
    }
    if (!clear) { blockedDrives++; continue; }
    if (dist) pave(vertical
      ? { x:rect.x+lane,y:rect.y+a0,w:road,h:dist }
      : { x:rect.x+a0,y:rect.y+lane,w:dist,h:road });
    const throat = Math.min(Math.floor(length/3), Math.ceil(3*u));
    for (let a=from ? -dist : length-throat; a<(from ? throat : length+dist); a++) {
      for (let d=0; d<end; d++) {
        labels[at(a,lane+d)] = 2;
        labels[at(a,lane+road-1-d)] = 2;
      }
    }
  }
  return { labels, stalls, capacity, blockedDrives, skipped:regions.length-sites.length, area:painted/sx/sy };
}
