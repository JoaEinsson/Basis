import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, expect, it, vi } from "vitest";
import { handleFixtureCommand } from "../dev/visualFixture";
import { Insights, calendarRange } from "./Insights";
const playCollection = vi.hoisted(() => vi.fn());
const report = vi.hoisted(() => vi.fn());
beforeEach(() => {
  playCollection.mockClear();
});
vi.mock("../lib/tauri", () => ({ getLibraryReport: report }));
vi.mock("../components/shell/LibraryContext", () => ({
  useLibraryContext: () => ({ library: { rootInstanceHash: "local" } }),
}));
vi.mock("../components/player/PlayerContext", () => ({
  usePlayer: () => ({ playCollection }),
}));
vi.mock("../components/library/ArtworkPlaceholder", () => ({
  ArtworkPlaceholder: () => null,
}));
it("uses whole local months and years for recap playback", async () => {
  const now = new Date(2025, 3, 1);
  expect(calendarRange("2024-02", now)).toMatchObject({
    from: new Date(2024, 1, 1).getTime(),
    until: new Date(2024, 2, 1).getTime(),
  });
  expect(calendarRange("2024-13", now)).toBeNull();
  expect(calendarRange("2027", now)).toBeNull();
  report
    .mockReset()
    .mockResolvedValue(
      handleFixtureCommand("library_insights", { kind: "rankings" }),
    );
  render(
    <MemoryRouter initialEntries={["/insights?period=2024"]}>
      <Insights />
    </MemoryRouter>,
  );
  const play = await screen.findByRole("button", { name: /Signal Bloom/ });
  expect(report).toHaveBeenCalledWith(
    "rankings",
    new Date(2024, 0, 1).getTime(),
    new Date(2025, 0, 1).getTime(),
    0,
    null,
  );
  fireEvent.click(play);
  expect(playCollection).toHaveBeenCalledWith(
    expect.any(Array),
    expect.any(String),
  );
  fireEvent.change(screen.getByLabelText("Period"), {
    target: { value: "month" },
  });
  fireEvent.change(screen.getByLabelText("Month"), { target: { value: "1" } });
  await waitFor(() =>
    expect(report).toHaveBeenLastCalledWith(
      "rankings",
      new Date(2024, 1, 1).getTime(),
      new Date(2024, 2, 1).getTime(),
      0,
      null,
    ),
  );
});

it("links ranked artists, changes periods and ignores stale responses", async () => {
  report.mockReset();
  let finish: (data: unknown) => void = () => {};
  const rankings = handleFixtureCommand("library_insights", {
    kind: "rankings",
  });
  report
    .mockResolvedValueOnce(rankings)
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue(
      handleFixtureCommand("library_insights", { kind: "duplicates" }),
    );
  render(
    <MemoryRouter initialEntries={["/insights"]}>
      <Insights />
    </MemoryRouter>,
  );
  expect(
    await screen.findByRole("link", { name: /^1 Northbound/ }),
  ).toHaveAttribute("href", expect.stringContaining("/artists/"));
  expect(screen.getByRole("link", { name: /Glass Signals/ })).toHaveAttribute(
    "href",
    expect.stringContaining("/albums/"),
  );
  expect(report.mock.calls[0][0]).toBe("rankings");
  expect(screen.getByRole("heading", { name: "Insights" })).toBeVisible();
  expect(screen.queryByText("Listening history")).not.toBeInTheDocument();
  expect(screen.queryByText("Signal Bloom")).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Period"), { target: { value: "7" } });
  await waitFor(() => expect(report).toHaveBeenCalledTimes(2));
  const [, start, end] = report.mock.calls[1];
  expect(end - start).toBe(7 * 86400000);
  fireEvent.click(screen.getByRole("button", { name: "Possible duplicates" }));
  expect(
    await screen.findByText("No possible duplicates."),
  ).toBeInTheDocument();
  finish(rankings);
  await waitFor(() =>
    expect(screen.queryByText("Top albums")).not.toBeInTheDocument(),
  );
});

it("opens rankings for old collections links without requesting the retired tab", async () => {
  report
    .mockReset()
    .mockResolvedValue(
      handleFixtureCommand("library_insights", { kind: "rankings" }),
    );
  render(
    <MemoryRouter initialEntries={["/insights?tab=collections"]}>
      <Insights />
    </MemoryRouter>,
  );
  await screen.findByRole("link", { name: /^1 Northbound/ });
  expect(report.mock.calls.map(([kind]) => kind)).toEqual(["rankings"]);
  expect(screen.queryByRole("button", { name: /compilations/i })).toBeNull();
});

it("keeps review rows passive and ignores playback-only updates", async () => {
  const sample = handleFixtureCommand("library_insights", {
    kind: "history",
  }) as import("../lib/types").LibraryReport;
  report.mockReset().mockResolvedValue({
    ...sample,
    artists: [],
    albums: [],
    rows: sample.rows.slice(0, 1),
  });
  render(
    <MemoryRouter initialEntries={["/insights?tab=metadata"]}>
      <Insights />
    </MemoryRouter>,
  );
  const path = await screen.findByText(sample.rows[0].track.relPath);
  fireEvent.click(path);
  expect(playCollection).not.toHaveBeenCalled();
  fireEvent(
    window,
    new CustomEvent("basis:library-projection-changed", {
      detail: { kinds: ["events"] },
    }),
  );
  expect(report).toHaveBeenCalledTimes(1);
});
it("uses the last event cursor and holds the period across pages", async () => {
  const sample = handleFixtureCommand("library_insights", {
    kind: "history",
  }) as import("../lib/types").LibraryReport;
  const cursor = { at: 1234, id: "event" };
  report
    .mockReset()
    .mockResolvedValueOnce({ ...sample, hasMore: true, cursor })
    .mockResolvedValue({ ...sample, artists: [], albums: [] });
  render(
    <MemoryRouter initialEntries={["/history"]}>
      <Insights />
    </MemoryRouter>,
  );
  const next = await screen.findByRole("button", { name: "Next" });
  expect(
    screen.getByRole("heading", { name: /Listening history/ }),
  ).toBeVisible();
  expect(
    screen.queryByRole("navigation", { name: "Insights" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByText("Top artists")).not.toBeInTheDocument();
  expect(screen.getByText("Signal Bloom")).toBeVisible();
  fireEvent.click(next);
  await screen.findByRole("button", { name: "Previous" });
  expect(report.mock.calls[1]).toEqual([
    "history",
    report.mock.calls[0][1],
    report.mock.calls[0][2],
    1,
    cursor,
  ]);
  fireEvent(
    window,
    new CustomEvent("basis:library-projection-changed", {
      detail: { kinds: ["events"] },
    }),
  );
  expect(report).toHaveBeenCalledTimes(2);
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  await waitFor(() => expect(report.mock.calls[2][4]).toBeNull());
});
