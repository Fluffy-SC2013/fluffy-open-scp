export const OFFICE_FIELDS = ["w1", "w2", "w3"] as const;
export type OfficeTier = (typeof OFFICE_FIELDS)[number];
type Budget = Partial<Record<OfficeTier | "workers", number | null>>;
export type OfficeParams = {
  type: "office";
  allocation?: Partial<Record<OfficeTier, number>>;
} & Partial<Record<OfficeTier | "minWorkers", number>>;

export function officeBudget(info?: Budget | null): Record<OfficeTier, number> {
  if (info && OFFICE_FIELDS.every(key => info[key] != null)) {
    return { w1: info.w1!, w2: info.w2!, w3: info.w3! };
  }
  return { w1: info?.workers ?? 0, w2: 0, w3: 0 };
}

export function validOffice(params: OfficeParams, info?: Budget | null): boolean {
  const budget = officeBudget(info);
  let total = 0;
  for (const key of OFFICE_FIELDS) {
    const value = params.allocation?.[key] ?? budget[key];
    if (!Number.isInteger(value) || value < 0 || value > budget[key]) return false;
    total += value;
  }
  return total >= 1 && total <= 100_000;
}
