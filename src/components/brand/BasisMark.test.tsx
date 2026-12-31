import { readFileSync } from "node:fs";
import { render } from "@testing-library/react";
import { expect, it } from "vitest";
import { BasisMark } from "./BasisMark";
it("serves the desktop identity in the mobile remote", () => {
  const mobile = new DOMParser().parseFromString(
    readFileSync("src-tauri/src/desktop/remote/phone.html", "utf8"),
    "text/html",
  );
  const desktop = render(<BasisMark />).container.querySelector("svg")!;
  const remote = mobile.querySelector("header svg")!;
  const geometry = (node: Element) =>
    Array.from(node.querySelectorAll("path"), (p) => p.getAttribute("d"));
  expect(remote.getAttribute("viewBox")).toEqual(
    desktop.getAttribute("viewBox"),
  );
  expect(geometry(remote)).toEqual(geometry(desktop));
});
