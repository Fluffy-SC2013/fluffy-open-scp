import { storageColor } from "./storageColor";
import { signAnimationParameter, type SignSettings } from "./signPaint";

// Match decal_library.rs: native palette components are doubled in the viewer DTO.
export function decalAppearance(colors: readonly string[], sign?: SignSettings) {
  const moving = sign?.effect === "marquee";
  const materialData: [number, number, number] = moving
    ? [0.4, sign.speed, 0.1] : [sign ? 0.4 : 0.5, 0, 0];
  return {
    category: sign ? 0 : 1,
    materialInstance: sign ? 0x73684efc : 0xe5390a98,
    materialData,
    colors: colors.map((hex, index) => {
      const native = storageColor(hex);
      if (moving) native[3] = signAnimationParameter(sign.axis, index);
      return native.map(value => value * 2);
    }),
  };
}
