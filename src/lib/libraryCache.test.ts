import { describe, expect, it, vi } from "vitest";
import { LibraryCache, queryGroup } from "./libraryCache";

describe("library reads", () => {
  it("shares pending queries, evicts failures and ignores superseded completions", async () => {
    const cache = new LibraryCache();
    let finish!: (value: string) => void;
    const old = vi.fn(
      () =>
        new Promise<string>((done) => {
          finish = done;
        }),
    );
    const first = cache.read("tracks", "page", old);
    expect(cache.read("tracks", "page", old)).toBe(first);
    expect(old).toHaveBeenCalledOnce();
    cache.invalidate(["tracks"]);
    const newer = cache.read("tracks", "page", async () => "current");
    finish("stale");
    await first;
    await newer;
    expect(cache.read("tracks", "page", old)).toBe(newer);
    await expect(
      cache.read("search", "s", async () => {
        throw new Error("bad input");
      }),
    ).rejects.toThrow("bad input");
    expect(await cache.read("search", "s", async () => "retry")).toBe("retry");
  });
  it("does not reuse an aborted A after A-B-A and isolates palette searches", async () => {
    const cache = new LibraryCache();
    const pending = vi.fn(() => new Promise<string>(() => {}));
    const first = cache.search(false, "a", pending);
    expect(cache.search(false, "a", pending)).toBe(first);
    const palette = cache.search(true, "a", pending);
    cache.search(false, "b", pending);
    const last = cache.search(false, "a", async () => "new");
    expect(last).not.toBe(first);
    expect(cache.search(true, "a", pending)).toBe(palette);
    expect(await last).toBe("new");
  });
  it("bounds completed entries by age, count and estimated serialized size", async () => {
    const cache = new LibraryCache();
    const now = vi.spyOn(performance, "now").mockReturnValue(0);
    try {
      const load = vi.fn(async () => "page");
      await cache.read("tracks", "first", load);
      now.mockReturnValue(31000);
      await cache.read("tracks", "first", load);
      expect(load).toHaveBeenCalledTimes(2);
      for (let n = 0; n < 48; n++)
        await cache.read("tracks", String(n), async () => "item");
      await cache.read("tracks", "first", load);
      expect(load).toHaveBeenCalledTimes(3);
      await cache.read("tracks", "oversized", async () =>
        "x".repeat(4 * 1024 * 1024),
      );
      expect(
        await cache.read("tracks", "oversized", async () => "reload"),
      ).toBe("reload");
    } finally {
      now.mockRestore();
    }
  });
  it("retains unrelated catalogs, including across a history refresh", async () => {
    const cache = new LibraryCache();
    const load = vi.fn(async () => ["album"]);
    await cache.read("catalog", "album", load);
    cache.invalidate(["tracks", "search"]);
    await cache.read("catalog", "album", load);
    expect(load).toHaveBeenCalledOnce();
    cache.invalidate();
    await cache.read("catalog", "album", load);
    expect(load).toHaveBeenCalledTimes(2);
    expect(
      queryGroup({
        entity: "album",
        query: {
          kind: "and",
          items: [
            { kind: "predicate", field: "favorite", op: "eq", value: true },
          ],
        },
        page: 0,
        pageSize: 10,
        sort: [],
      }),
    ).toBe("tracks");
  });
});
