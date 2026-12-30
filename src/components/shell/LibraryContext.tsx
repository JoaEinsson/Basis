import { tr } from "../../lib/i18n";
import { createContext, useContext } from "react";
import type {
  LibraryScanEvent,
  LibrarySummary,
  ViewDefinition,
} from "../../lib/types";

export type LibraryContextValue = {
  library: LibrarySummary | null;
  scan: LibraryScanEvent | null;
  libraryError: string | null;
  views: ViewDefinition[];
  customFields?: Record<string, import("../../lib/bindings").FieldDefinition>;
  choosingLibrary: boolean;
  recentLibraries?: string[];
  chooseLibrary: (recent?: string) => Promise<void>;
  refreshViews: () => Promise<void>;
  pinned: string[];
  viewWarnings?: string[];
};

export const destinations = [
  { id: "builtin:playlists", name: tr("Playlists"), path: "/playlists" },
  { id: "builtin:insights", name: tr("Insights"), path: "/insights" },
] as const;

export type NavigationItem =
  | ViewDefinition
  | ((typeof destinations)[number] & { pin_to_sidebar: boolean });

export function navigationItems(
  views: ViewDefinition[],
  pinned: string[],
  hasLibrary: boolean,
) {
  const items = new Map<string, NavigationItem>();
  for (const view of views) items.set(view.id, view);
  if (hasLibrary) {
    for (const item of destinations)
      items.set(item.id, { ...item, pin_to_sidebar: pinned.includes(item.id) });
  }
  const ordered: NavigationItem[] = [];
  for (const id of pinned) {
    const item = items.get(id);
    if (item) ordered.push(item);
    items.delete(id);
  }
  return [...ordered, ...items.values()];
}

export const LibraryContext = createContext<LibraryContextValue | null>(null);

export function useCustomFields() {
  return useContext(LibraryContext)?.customFields;
}

export function useLibraryContext(): LibraryContextValue {
  const context = useContext(LibraryContext);
  if (context === null) {
    throw new Error("Library context is only available inside the Basis shell");
  }
  return context;
}
