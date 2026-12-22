import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { ControllerDisplaySource } from "./ControllerDisplaySource";

it("selects a view for an always connected display without a power switch", () => {
  const html = renderToStaticMarkup(<ControllerDisplaySource id="studio" initial="Live mixer" />);
  expect(html).toContain('selected="">Live mixer');
  expect(html).toContain(">Session</option>");
  expect(html).not.toMatch(/checkbox|switch|>Off</);
});

it("makes live performance routing clear in the gallery", () => {
  const html = renderToStaticMarkup(<ControllerDisplaySource id="studio" initial="Components" />);
  expect(html).toContain("Musical inputs and parameter mappings stay live");
});
