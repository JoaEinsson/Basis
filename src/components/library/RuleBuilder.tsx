import { tr } from "../../lib/i18n";
import {
  customLabel,
  fieldKeys,
  type Definitions,
} from "../../lib/customFields";
import { useCustomFields } from "../shell/LibraryContext";
import { useState } from "react";
import type { Expr, QueryField } from "../../lib/types";
type Predicate = Extract<Expr, { kind: "predicate" }>;
const units: Partial<Record<QueryField, string>> = {
  year: "",
  rating: "",
  duration: "seconds",
  bitrate: "kbps",
  sampleRate: "Hz",
  bitDepth: "bits",
  channels: "",
  playCount: "",
  track: "",
  disc: "",
};
const fields: QueryField[] = [
  "artist",
  "album",
  "albumArtist",
  "title",
  "genre",
  "composer",
  "labels",
  "codec",
  "path",
  "favorite",
  ...(Object.keys(units) as QueryField[]),
];
const operators = {
  contains: "contains",
  eq: "=",
  neq: "≠",
  gt: ">",
  gte: "≥",
  lt: "<",
  lte: "≤",
  startsWith: "starts with",
  in: "in",
};
function label(field: QueryField, defs?: Definitions) {
  const custom = customLabel(field, defs);
  if (custom) return custom;
  const name =
    field === "codec"
      ? tr("Format")
      : field.charAt(0).toUpperCase() +
        field.slice(1).replace(/[A-Z]/g, (c) => " " + c.toLowerCase());
  return units[field] ? tr(name) + " (" + tr(units[field]!) + ")" : tr(name);
}
export function describeRule(rule: Expr, defs?: Definitions): string {
  switch (rule.kind) {
    case "predicate":
      if (
        rule.field === "favorite" &&
        typeof rule.value === "boolean" &&
        (rule.op === "eq" || rule.op === "neq")
      )
        return (rule.op === "eq") === rule.value
          ? tr("Favorites")
          : tr("Not favorites");
      return [
        label(rule.field, defs),
        tr(operators[rule.op]),
        rule.field === "duration" && typeof rule.value === "number"
          ? rule.value / 1000
          : typeof rule.value === "boolean"
            ? tr(rule.value ? "Yes" : "No")
            : String(rule.value),
      ].join(" ");
    case "text":
      return rule.value;
    case "not":
      return tr("Not (") + describeRule(rule.item, defs) + ")";
    default:
      return rule.items.length
        ? "(" +
            rule.items
              .map((item) => describeRule(item, defs))
              .join(rule.kind === "and" ? " and " : " or ") +
            ")"
        : tr("All tracks");
  }
}
export function RuleBuilder({
  onAdd,
  action = tr("Add rule"),
}: {
  onAdd: (rule: Predicate) => void;
  action?: string;
}) {
  const [field, setField] = useState<QueryField>("artist");
  const [op, setOp] = useState<Predicate["op"]>("contains");
  const [text, setText] = useState("");
  const defs = useCustomFields();
  const numberField = field.startsWith("custom:number:");
  const date = field.startsWith("custom:date:");
  const numeric = field in units || numberField;
  const boolean = field === "favorite" || field.startsWith("custom:boolean:");
  const choices: Predicate["op"][] =
    numeric || date
      ? ["eq", "neq", "gt", "gte", "lt", "lte"]
      : boolean
        ? ["eq"]
        : ["contains", "eq", "neq", "startsWith"];
  const value = boolean
    ? text !== "false"
    : numeric
      ? Number(text) * (field === "duration" ? 1000 : 1)
      : text.trim();
  const valid =
    boolean ||
    (!!text.trim() &&
      (!numeric ||
        (numberField
          ? Number.isFinite(value)
          : Number.isSafeInteger(value) && Number(value) >= 0)));
  return (
    <div className="rule-builder">
      <select
        aria-label={tr("Field")}
        value={field}
        onChange={(e) => {
          const next = e.target.value as QueryField;
          setField(next);
          setOp(
            next in units || next === "favorite" || next.startsWith("custom:")
              ? "eq"
              : "contains",
          );
          setText("");
        }}
      >
        {[...fields, ...fieldKeys(defs)].map((f) => (
          <option key={f} value={f}>
            {label(f, defs)}
          </option>
        ))}
      </select>
      {!boolean && (
        <select
          aria-label={tr("Comparison")}
          value={op}
          onChange={(e) => setOp(e.target.value as Predicate["op"])}
        >
          {choices.map((c) => (
            <option key={c} value={c}>
              {tr(operators[c])}
            </option>
          ))}
        </select>
      )}
      {boolean ? (
        <select
          aria-label={tr("Value")}
          value={text || "true"}
          onChange={(e) => setText(e.target.value)}
        >
          <option value="true">{tr("Yes")}</option>
          <option value="false">{tr("No")}</option>
        </select>
      ) : (
        <input
          aria-label={tr("Value")}
          placeholder={tr("Value")}
          type={numeric ? "number" : date ? "date" : "text"}
          step={numberField ? "any" : field === "duration" ? 0.001 : 1}
          min={numeric && !numberField ? 0 : undefined}
          value={text}
          maxLength={1024}
          onChange={(e) => setText(e.target.value)}
        />
      )}
      <button
        type="button"
        disabled={!valid}
        onClick={() => {
          onAdd({ kind: "predicate", field, op, value });
          setText("");
        }}
      >
        {action}
      </button>
    </div>
  );
}
export type Rules = { kind: "and" | "or"; items: Expr[] };
export function rulesFrom(query?: Expr): Rules {
  if (query?.kind === "and" || query?.kind === "or") return query;
  return { kind: "and", items: query ? [query] : [] };
}
export function PlaylistRules({
  rules,
  change,
}: {
  rules: Rules;
  change: (rules: Rules) => void;
}) {
  const defs = useCustomFields();
  return (
    <div className="playlist-rules">
      <select
        aria-label={tr("Match rules")}
        value={rules.kind}
        onChange={(e) =>
          change({ ...rules, kind: e.target.value as Rules["kind"] })
        }
      >
        <option value="and">{tr("Match all")}</option>
        <option value="or">{tr("Match any")}</option>
      </select>
      {rules.items.map((rule, i) => (
        <button
          type="button"
          key={i}
          aria-label={tr("Remove ") + describeRule(rule, defs)}
          onClick={() =>
            change({
              ...rules,
              items: rules.items.filter((_, idx) => idx !== i),
            })
          }
        >
          {describeRule(rule, defs)} ×
        </button>
      ))}
      {rules.items.length < 50 && (
        <RuleBuilder
          onAdd={(rule) => change({ ...rules, items: [...rules.items, rule] })}
        />
      )}
    </div>
  );
}
