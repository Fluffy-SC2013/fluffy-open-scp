import { expect, it } from "vitest";
import { scmodIdError, suggestModId } from "./useScmodConvert";
it("mirrors the SCMOD identity contract when suggesting an ID from a display name", () => {
  expect(suggestModId("My Cool Mod!")).toBe("org.openscp.legacy.my-cool-mod");
  expect(suggestModId("42 things")).toBe("org.openscp.legacy.mod-42-things");
  expect(suggestModId("兰州地图")).toBe("org.openscp.legacy.mod");
  for (const id of [
    "org.openscp.legacy.my-cool-mod",
    "a.b",
    "org.a1.b2-c3",
    "x".repeat(120) + ".y",
  ]) {
    expect(scmodIdError(id)).toBe("");
  }
  for (const id of [
    "No Dots",
    "org.a..b",
    "org.a.b-",
    "org.a--b",
    "org.A.b",
    "",
    "x".repeat(129) + ".y",
  ]) {
    expect(scmodIdError(id)).toBe("distribution.convert.invalidId");
  }
});
