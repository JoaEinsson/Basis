import { act, render, fireEvent } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { useGridWindow } from "./useGridWindow";

function Example() {
  const { ref, start, end, top, bottom } = useGridWindow(150, "normal");
  return (
    <div className="main-canvas">
      <div
        ref={ref}
        style={{ gridTemplateColumns: "100px 100px 100px", rowGap: 10 }}
        data-range={[start, end, top, bottom].join(",")}
      >
        <button style={{ height: 90 }}>Tile</button>
      </div>
    </div>
  );
}
it("keeps grid height while windowing rows and preserves keyboard traversal", async () => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  const h = vi
    .spyOn(HTMLElement.prototype, "offsetHeight", "get")
    .mockReturnValue(90);
  const canvasHeight = vi
    .spyOn(HTMLElement.prototype, "clientHeight", "get")
    .mockReturnValue(300);
  try {
    const { container, getByText } = render(<Example />);
    const grid = container.querySelector<HTMLElement>("[data-range]")!;
    expect(grid.dataset.range).toBe("0,18,0,4390");
    vi.spyOn(grid, "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, -1200, 320, 4990),
    );
    await act(async () => {
      fireEvent.scroll(grid.parentElement!);
      await new Promise(requestAnimationFrame);
    });
    expect(grid.dataset.range).toBe("27,54,890,3190");
    const tile = getByText("Tile");
    tile.focus();
    fireEvent.keyDown(tile, { key: "Tab" });
    expect(grid.dataset.range).toBe("0,150,0,0");
    tile.blur();
    fireEvent.pointerUp(document);
    expect(grid.dataset.range).toBe("27,54,890,3190");
  } finally {
    h.mockRestore();
    canvasHeight.mockRestore();
    vi.unstubAllGlobals();
  }
});
