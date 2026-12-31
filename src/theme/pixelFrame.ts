import css from "./pixel.css?inline";
import jersey from "./fonts/jersey-10.woff2?url";
import { validPixelArt, type PixelArt } from "./pixelArt";

// Mount one owned stylesheet so switching themes also cleans up portal styling.
// Only base64 PNG bytes and validated icon names may enter these templates.
export function mountFrame(art: PixelArt, palette: "night" | "dusk") {
  if (!validPixelArt(art)) return;
  const root = document.documentElement;
  const style = document.createElement("style");
  const properties: string[] = [];
  const icons: string[] = [];
  for (const [slot, data] of Object.entries(art)) {
    const url = 'url("data:image/png;base64,' + data + '")';
    if (slot.startsWith("icon-")) {
      const selector = "svg.lucide-" + slot.slice(5);
      icons.push(
        selector +
          "{mask:" +
          url +
          " center/contain no-repeat;background-color:currentColor;image-rendering:pixelated}" +
          selector +
          ">*{visibility:hidden}",
      );
    } else {
      const key = slot.replace(/-dusk$/, "");
      if (
        (key === "sky" || key === "falls") &&
        (palette === "dusk") !== slot.endsWith("-dusk")
      )
        continue;
      properties.push("--mv-pixel-" + key + ":" + url);
    }
  }
  style.dataset.pixelFrame = "";
  style.textContent =
    '@font-face{font-family:BasisPixel;src:url("' +
    jersey +
    '") format("woff2");font-display:swap}' +
    css +
    "@media (forced-colors:none){html[data-pixel-palette]{" +
    properties.join(";") +
    "}" +
    icons.join("") +
    "}";
  root.dataset.pixelPalette = palette;
  document.head.append(style);
  return () => {
    style.remove();
    delete root.dataset.pixelPalette;
  };
}
