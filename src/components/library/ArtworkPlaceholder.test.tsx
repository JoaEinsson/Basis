import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  getArtworkThumbnail: vi.fn(),
}));

vi.mock("../../lib/tauri", () => mocks);

import { ArtworkPlaceholder } from "./ArtworkPlaceholder";

describe("ArtworkPlaceholder", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.getArtworkThumbnail.mockResolvedValue(
      "data:image/webp;base64,fixture",
    );
  });

  it("keeps the stable fallback until the decoded artwork has loaded", async () => {
    const { container } = render(
      <ArtworkPlaceholder title="Glass Signals" artworkKey="artwork:key" />,
    );
    const frame = container.querySelector(".artwork-placeholder");

    expect(frame).toHaveTextContent("GS");
    expect(frame).not.toHaveAttribute("data-has-artwork");

    await waitFor(() =>
      expect(container.querySelector("img")).toBeInTheDocument(),
    );
    expect(frame).toHaveAttribute("data-loading", "true");
    fireEvent.load(container.querySelector("img")!);

    expect(frame).toHaveAttribute("data-has-artwork", "true");
    expect(frame).not.toHaveAttribute("data-loading");
    expect(mocks.getArtworkThumbnail).toHaveBeenCalledWith("artwork:key", 256);
  });

  it("ignores stale observer callbacks and restores cached art on re-entry", async () => {
    const notify: Array<(...visible: boolean[]) => void> = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(report: (entries: { isIntersecting: boolean }[]) => void) {
          notify.push((...visible) =>
            report(visible.map((isIntersecting) => ({ isIntersecting }))),
          );
        }
        observe() {}
        disconnect() {}
      },
    );
    try {
      const { container, rerender } = render(
        <ArtworkPlaceholder title="First" artworkKey="previous" />,
      );
      expect(mocks.getArtworkThumbnail).not.toHaveBeenCalled();
      rerender(<ArtworkPlaceholder title="Second" artworkKey="visible" />);
      // An entry that was queued before disconnect must not start an old read.
      act(() => notify[0](true));
      act(() => notify[1](true, false));
      expect(mocks.getArtworkThumbnail).not.toHaveBeenCalled();
      act(() => notify[1](true));
      await waitFor(() =>
        expect(container.querySelector("img")).toBeInTheDocument(),
      );
      fireEvent.load(container.querySelector("img")!);
      act(() => notify[0](false));
      expect(container.querySelector("img")).toBeInTheDocument();
      act(() => notify[1](false));
      expect(container.querySelector("img")).toBeNull();
      act(() => notify[1](true));
      expect(container.querySelector("img")).toBeInTheDocument();
      expect(mocks.getArtworkThumbnail).toHaveBeenCalledExactlyOnceWith(
        "visible",
        256,
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("keeps separate cache requests for high-DPI hero artwork", async () => {
    const { container } = render(
      <>
        <ArtworkPlaceholder
          title="Glass Signals card"
          artworkKey="artwork:shared"
        />
        <ArtworkPlaceholder
          title="Glass Signals hero"
          artworkKey="artwork:shared"
          dimension={512}
        />
      </>,
    );

    await waitFor(() =>
      expect(container.querySelectorAll("img")).toHaveLength(2),
    );
    expect(mocks.getArtworkThumbnail).toHaveBeenCalledWith(
      "artwork:shared",
      256,
    );
    expect(mocks.getArtworkThumbnail).toHaveBeenCalledWith(
      "artwork:shared",
      512,
    );
  });
});
