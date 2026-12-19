import { effectScope, nextTick, shallowRef } from "vue";
import { expect, it, vi } from "vitest";
import type { PackageHistory } from "@/api/tauri";
import { usePackageStats } from "./usePackageStats";

const packageStats = vi.hoisted(() => vi.fn());
vi.mock("@/api/data-source", () => ({ createDataSource: () => ({ packageStats }) }));

it("skips unchanged history and drops outstanding results when history is cleared", async () => {
  const scope = effectScope();
  const history = shallowRef([{ path: "a.package", size: 1 }] as PackageHistory[]);
  let finish!: (result: unknown) => void;
  packageStats.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  const page = scope.run(() => usePackageStats(() => history.value))!;
  history.value = [...history.value];
  await nextTick();
  expect(packageStats).toHaveBeenCalledTimes(1);
  history.value = [];
  await nextTick();
  finish({ total: 1 });
  await nextTick();
  expect(page.stats.value).toBeNull();
  expect(page.loading.value).toBe(false);
  scope.stop();
});
