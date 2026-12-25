import { expect, it } from "vitest";
import { i18n } from "@/locales";
import { directoryError } from "./directoryError";
it("explains SimCityData versus saves for both languages", () => {
  const old=i18n.global.locale.value;
  try {
    for (const locale of ["zh-CN","en-US"] as const) {
      i18n.global.locale.value=locale;
      const text=directoryError({code:"simcity_data_required",message:"directories.invalidData"});
      expect(text).toContain("SimCityData");expect(text).toContain("SimCityUserData");
      expect(text).not.toContain("directories.invalidData");
    }
  } finally { i18n.global.locale.value=old; }
});
