export function storageColor(hex: string): [number, number, number, number] {
  const convert = (v: number) =>
    (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4) / 2;
  return [
    convert(parseInt(hex.slice(1, 3), 16) / 255),
    convert(parseInt(hex.slice(3, 5), 16) / 255),
    convert(parseInt(hex.slice(5, 7), 16) / 255),
    0,
  ];
}
