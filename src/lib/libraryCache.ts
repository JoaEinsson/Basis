import type { Expr, QueryField, QueryRequest } from "./types";

type Group = "catalog" | "tracks" | "search";
type Entry = {
  group: Group;
  value: Promise<unknown>;
  expires: number;
  bytes: number;
};
const budget = 8 * 1024 * 1024;

const historyFields = new Set<QueryField>([
  "playCount",
  "lastPlayed",
  "lastRecent",
  "favorite",
]);

function dependsOnHistory(query: Expr): boolean {
  switch (query.kind) {
    case "and":
    case "or":
      return query.items.some(dependsOnHistory);
    case "not":
      return dependsOnHistory(query.item);
    case "predicate":
      return historyFields.has(query.field);
    case "text":
      return false;
  }
}

export function queryGroup<
  T extends Pick<QueryRequest, "entity" | "sort" | "query">,
>(request: T): Group {
  if (
    request.entity === "track" ||
    dependsOnHistory(request.query) ||
    request.sort.some((item) => historyFields.has(item.field))
  )
    return "tracks";
  return "catalog";
}

export class LibraryCache {
  private readonly entries = new Map<string, Entry>();
  private bytes = 0;
  private readonly searches = new Map<boolean, string>();

  search<T>(palette: boolean, request: string, load: () => Promise<T>) {
    const key = (palette ? "palette:" : "search:") + request;
    const previous = this.searches.get(palette);
    // A → B → A must not rejoin a request cancelled by B.
    if (
      previous &&
      previous !== key &&
      this.entries.get(previous)?.expires === Infinity
    )
      this.remove(previous);
    this.searches.set(palette, key);
    return this.read("search", key, load);
  }
  private remove(key: string) {
    this.bytes -= this.entries.get(key)?.bytes ?? 0;
    this.entries.delete(key);
  }
  invalidate(groups?: Group[]) {
    for (const [key, entry] of this.entries)
      if (!groups || groups.includes(entry.group)) this.remove(key);
  }
  read<T>(group: Group, key: string, load: () => Promise<T>): Promise<T> {
    const cached = this.entries.get(key);
    if (cached && cached.expires > performance.now()) {
      this.entries.delete(key);
      this.entries.set(key, cached);
      return cached.value as Promise<T>;
    }
    this.remove(key);
    const value = load();
    const entry = { value, group, expires: Infinity, bytes: 0 };
    this.entries.set(key, entry);
    if (this.entries.size > 48) this.remove(this.entries.keys().next().value!);
    void value.then(
      (data) => {
        if (this.entries.get(key) !== entry) return;
        entry.expires = performance.now() + 30_000;
        entry.bytes = 2 * (key.length + JSON.stringify(data).length);
        this.bytes += entry.bytes;
        while (this.bytes > budget)
          this.remove(this.entries.keys().next().value!);
      },
      () => {
        if (this.entries.get(key) === entry) this.remove(key);
      },
    );
    return value;
  }
}

export const libraryCache = new LibraryCache();
