import { expect, it } from "vitest";
import { message, resolveLanguage, tr, viewTitle } from "./i18n";
import catalog from "./pt-BR.json";

it("supports device selection and an English fallback", () => {
  expect(resolveLanguage("system", "pt-BR")).toBe("pt-BR");
  expect(resolveLanguage("system", "fr")).toBe("en");
  expect(resolveLanguage("en", "pt-BR")).toBe("en");
  expect(resolveLanguage("pt-BR", "en")).toBe("pt-BR");
  expect(tr("Play", "pt-BR")).toBe("Reproduzir");
  expect(tr("Import Playlist", "pt-BR")).toBe("Importar playlist");
  expect(tr("Export Playlist", "pt-BR")).toBe("Exportar playlist");
  expect(tr("Unmapped", "pt-BR")).toBe("Unmapped");
  expect(tr("constructor", "pt-BR")).toBe("constructor");
  expect(viewTitle({ name: "Home", id: "personal" })).toBe("Home");
  expect(message("Actions for {0}", "$1 {0}")).toBe("Actions for $1 {0}");
});
it("preserves all placeholders in translated messages", () => {
  for (const [key, value] of Object.entries(catalog)) {
    expect(value.trim()).not.toBe("");
    expect(value.match(/\{\d+\}/g)?.sort(), key).toEqual(
      key.match(/\{\d+\}/g)?.sort(),
    );
  }
});
