import { expect,it } from "vitest";
import { propLayout,turnProp,type PropLayout } from "./propLayout";

const input: PropLayout = { pattern:"scatter", seed:42, count:9, category:"trees", spacing:4 };
it("scatters reproducibly within the lot and leaves existing prop centers clear",()=>{
  const place = (seed:number) => propLayout({...input,seed}, [5,0,1], [24,24], [
    { kind:"prop", transform:{matrix:[1,0,0,0,1,0,0,0,1,5,0,1]} } as import("@/api/tauri").PropUnit,
  ], 4);
  const a = place(42);
  expect(a).toEqual(place(42));
  expect(a).not.toEqual(place(43));
  expect(a).toHaveLength(9);
  for(const {position:[x,y,z]} of a) {
    expect(Math.max(Math.abs(x),Math.abs(y))).toBeLessThanOrEqual(11);
    expect(Math.hypot(x-5,y)).toBeGreaterThanOrEqual(4);
    expect(z).toBe(1);
  }
});
it("aligns parked vehicles and rotates only the basis",()=>{
  const row = propLayout({...input,pattern:"rowY",category:"vehicles",count:3},[0,0,0],[32,32],[],3);
  expect(row.map(p=>p.position)).toEqual([[0,-4,0],[0,0,0],[0,4,0]]);
  const matrix = [1,0,0,0,1,0,0,0,1,2,3,4];
  turnProp(matrix,row[0].angle);
  expect(Math.abs(matrix[1])).toBeCloseTo(1);
  expect(matrix.slice(9)).toEqual([2,3,4]);
});
