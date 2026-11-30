import { expect, it } from "vitest";
import { flowErrorMessage } from "./useMapProject";
it("unwraps native flow errors without losing the diagnostic", () => {
  expect(flowErrorMessage({code:"flow_error",message:"mapEditor.highwayRequired"})).toBe("mapEditor.highwayRequired");
  expect(flowErrorMessage('{"code":"flow_error","message":"mapEditor.highwayRequired"}')).toBe("mapEditor.highwayRequired");
  expect(flowErrorMessage(new Error("disk failure"))).toBe("disk failure");
});
