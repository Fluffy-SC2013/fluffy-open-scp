import { planLights, type LightInput } from "./structureLights";
self.onmessage = ({ data }: MessageEvent<LightInput>) => {
  try {
    self.postMessage(planLights(data));
  } catch {
    self.postMessage(null);
  }
};
