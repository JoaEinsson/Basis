import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";

afterEach(() => {
  clearMocks();
  vi.doUnmock("./i18n");
  vi.resetModules();
});

it.each(["pt-BR", "en"])("passes %s to native file dialogs", async (locale) => {
  vi.doMock("./i18n", () => ({ locale, tr: (value: string) => value }));
  const calls: Record<string, unknown> = {};
  mockIPC((command, args) => {
    calls[command] = args;
    return null;
  });
  const api = await import("./tauri");
  const library = {
    libraryId: "library",
    rootInstanceHash: "instance",
    rootPath: "/music",
    trackCount: 4,
    status: "ready" as const,
  };
  await api.chooseLibraryRoot();
  await api.libraryData.backup(library);
  await api.libraryData.select(library);
  await api.openAudioFiles(true);
  await api.metadataApi.cover();
  await api.listening.lrc();
  await api.previewImport();
  await api.exchangePlaylist("list");
  await api.choosePlaylistTrack();
  await api.copyPlaylist("list", "start");
  const portuguese = locale === "pt-BR";
  const folder = { libraryId: "library", rootHash: "instance", portuguese };
  expect(calls).toEqual({
    library_choose_root: { recent: null, portuguese },
    library_backup: folder,
    library_select_backup: folder,
    desktop_open_files: { choose: true, portuguese },
    metadata_cover: { portuguese },
    listening_lrc: { contents: null, portuguese },
    preview_import: { portuguese },
    playlist_exchange: { exportId: "list", portuguese },
    playlist_relink: { portuguese },
    playlist_copy: { id: "list", action: "start", portuguese },
  });
});
