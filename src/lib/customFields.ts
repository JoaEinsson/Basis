import { tr } from "./i18n";
import type { FieldDefinition, FieldValue, QueryField } from "./bindings";
import type { TrackDto } from "./types";

export type Definitions = Record<string, FieldDefinition>;
export function fieldKeys(defs: Definitions = {}): QueryField[] {
  return Object.entries(defs)
    .sort(([, a], [, b]) => a.name.localeCompare(b.name))
    .map(([id, def]) => `custom:${def.kind}:${id}` as QueryField);
}
export function customLabel(field: QueryField, defs: Definitions = {}) {
  if (!field.startsWith("custom:")) return;
  const [, kind, id] = field.split(":");
  return defs[id]?.kind === kind ? defs[id].name : tr("Unavailable field");
}
export function displayValue(v?: FieldValue) {
  if (v === null || v === undefined) return tr("Not set");
  if (typeof v === "boolean") return v ? tr("Yes") : tr("No");
  return Array.isArray(v) ? v.join("; ") : String(v);
}
export function columnText(track: TrackDto, field: QueryField) {
  const [, kind, id] = field.split(":");
  const items = track.customFields?.[id];
  if (!items?.length) return tr("Not set");
  if (kind === "boolean") return displayValue(items[0] === "true");
  return displayValue(items);
}
