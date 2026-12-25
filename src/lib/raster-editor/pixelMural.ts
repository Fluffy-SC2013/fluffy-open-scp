export const muralKinds = ["bot", "skyline", "bloom"] as const;
export type MuralKind = typeof muralKinds[number];

// Construct on a coarse grid, then expand whole cells into the four native paint masks.
export function pixelMural(kind: MuralKind, seed: number) {
  let state = seed >>> 0;
  function random(n: number) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor(state / 4294967296 * n);
  }
  const cols = kind === "skyline" ? 32 : 16;
  const width = cols*4, height = 64;
  const pixels = new Uint8ClampedArray(width*height*4);
  const ink = 1+random(3);
  const accent = 1+ink%3;
  function cell(x:number,y:number,slot:number) {
    if (x<0 || y<0 || x>=cols || y>=16) return;
    for(let j=0;j<4;j++) for(let i=0;i<4;i++) {
      const start = ((4*y+j)*width+4*x+i)*4;
      pixels.fill(0,start,start+4);
      if (slot) pixels[start+slot-1] = 255;
    }
  }
  if (kind === "bot") {
    const eye = 4+random(2);
    for(let y=2;y<14;y++) {
      const span = y<4 ? 2+random(3) : y<10 ? 5+random(3) : 3+random(4);
      for(let x=1;x<=span;x++) {
        const slot = y===6 && x===eye ? 4 : y===6 && x>=eye-1 ? 0 :
          y===9 && x<4 ? 0 : x===span || !random(6) ? accent : ink;
        cell(8-x,y,slot);
        cell(7+x,y,slot);
      }
    }
  } else if (kind === "skyline") {
    const sun = 6+random(19);
    for(let y=-4;y<=4;y++) for(let x=-4;x<=4;x++)
      if(x*x+y*y<=16) cell(sun+x,6+y, y>1 ? accent : 4);
    for(let x=1;x<30;) {
      const top=3+random(9), span=2+random(4);
      for(let y=top;y<15;y++) for(let i=0;i<span && x+i<31;i++)
        cell(x+i,y,y>top && (y-top)%2 && !(i%2) && random(3) ? 4 : ink);
      x+=span+1;
    }
  } else {
    for(let y=8;y<15;y++) cell(8,y,accent);
    for(let i=1;i<=4;i++) {
      cell(8+i,14-i,accent);
      cell(8-i,13-i,accent);
    }
    for(let x=0;x<6;x++) for(let y=0;y<6;y++) {
      const radius=x*x+y*y;
      if(radius>28 || (radius>12 && !random(3))) continue;
      const slot=radius<5 ? 4 : random(5) ? ink : accent;
      for(const a of [7-x,8+x]) for(const b of [6-y,7+y]) cell(a,b,slot);
    }
  }
  return { width, height, pixels };
}
