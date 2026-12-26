import { it, expect, vi } from "vitest";
import { requestThumbnail } from "./thumbnailQueue";
const fetchCover = vi.hoisted(() => vi.fn());
vi.mock("../../lib/tauri", () => ({ getArtworkThumbnail: fetchCover }));

it("limits active artwork reads, deduplicates, drops queued work and prioritizes transport", async () => {
  const pending = new Map<string, (value: string | null) => void>();
  fetchCover.mockImplementation(
    (key: string) =>
      new Promise<string | null>((done) => pending.set(key, done)),
  );
  const receive = vi.fn();
  const cancel = requestThumbnail("shared", 128, false, vi.fn());
  requestThumbnail("shared", 128, false, receive);
  cancel?.();
  for (const key of ["b", "c", "d", "e"])
    requestThumbnail(key, 128, false, vi.fn());
  requestThumbnail("cancelled", 128, false, vi.fn())?.();
  requestThumbnail("playing", 64, true, vi.fn());
  expect(fetchCover).toHaveBeenCalledTimes(4);
  pending.get("shared")!("picture");
  await vi.waitFor(() =>
    expect(fetchCover).toHaveBeenLastCalledWith("playing", 64),
  );
  expect(receive).toHaveBeenCalledWith("picture");
  requestThumbnail("shared", 128, false, receive);
  expect(receive).toHaveBeenCalledTimes(2);
  for (const done of pending.values()) done(null);
  await vi.waitFor(() => expect(fetchCover).toHaveBeenLastCalledWith("e", 128));
  pending.get("e")!(null);
  await vi.waitFor(() => expect(fetchCover).toHaveBeenCalledTimes(6));
  expect(fetchCover).not.toHaveBeenCalledWith("cancelled", 128);
});

it("retries failed and missing thumbnails", async () => {
  fetchCover
    .mockRejectedValueOnce(new Error("missing"))
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce("retry");
  for (const expected of [null, null, "retry"]) {
    expect(
      await new Promise((done) => requestThumbnail("retry", 256, false, done)),
    ).toBe(expected);
  }
});
