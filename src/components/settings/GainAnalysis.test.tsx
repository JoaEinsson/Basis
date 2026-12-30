import { render, screen, fireEvent } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { GainAnalysis } from "./GainAnalysis";
import type { LibrarySummary } from "../../lib/bindings";

const analyze = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ playerAnalyzeGain: analyze }));
const library: LibrarySummary = {
  libraryId: "one",
  rootInstanceHash: "root",
  rootPath: "",
  status: "ready",
  trackCount: 10,
};
it("reattaches to an active job, cancels during bypass and retries after a failed track", async () => {
  analyze
    .mockResolvedValueOnce({ running: true, processed: 3, total: 10 })
    .mockResolvedValueOnce({ cancelled: true })
    .mockResolvedValueOnce({ total: 10, failed: 1 })
    .mockResolvedValueOnce({ total: 10, analyzed: 1 });
  render(<GainAnalysis library={library} />);
  expect(await screen.findByRole("progressbar")).toHaveValue(3);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await screen.findByText("Analysis cancelled");
  expect(analyze).toHaveBeenLastCalledWith("one", "root", "cancel");
  fireEvent.click(screen.getByRole("button", { name: "Analyze volume" }));
  await screen.findByText("Failed tracks: 1");
  fireEvent.click(screen.getByRole("button", { name: "Analyze volume" }));
  await screen.findByText("Analyzed tracks: 1");
  expect(analyze).toHaveBeenLastCalledWith("one", "root", "start");
});
it("disables analysis for an empty library and shows errors without dropping the controls", async () => {
  analyze.mockResolvedValueOnce({}).mockRejectedValueOnce(new Error("offline"));
  const view = render(<GainAnalysis library={{ ...library, trackCount: 0 }} />);
  expect(screen.getByRole("button")).toBeDisabled();
  view.rerender(<GainAnalysis library={library} />);
  fireEvent.click(screen.getByRole("button"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Volume analysis failed",
  );
  expect(screen.getByRole("button")).toBeEnabled();
});
