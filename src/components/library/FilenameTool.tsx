import { useEffect, useRef, useState } from "react";
import type { Details } from "../../lib/bindings";
import { message, tr } from "../../lib/i18n";
import {
  filenamePatterns,
  fromFilename,
  changedFields,
  fields,
  value,
  type FilenamePattern,
} from "../../lib/metadata";
import { Button, Toggle } from "../ui";

function patternLabel(key: FilenamePattern) {
  const labels = filenamePatterns[key].map((k) => fields[k]);
  if (key === "folders")
    return labels.slice(0, 2).join(" / ") + " / " + labels.slice(2).join(" - ");
  if (key === "disc") return labels[0] + "-" + labels[1] + " - " + labels[2];
  return labels.join(" - ");
}

export function FilenameTool({
  rows,
  apply,
}: {
  rows: Details[];
  apply: (updates: Map<string, Details>) => void;
}) {
  const [open, setOpen] = useState(false);
  const selector = useRef<HTMLSelectElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const opened = useRef(false);
  useEffect(() => {
    if (open) {
      opened.current = true;
      selector.current?.focus({ preventScroll: true });
      selector.current
        ?.closest(".filename-tool")
        ?.scrollIntoView?.({ block: "nearest" });
    } else if (opened.current) trigger.current?.focus();
  }, [open]);
  const [pattern, setPattern] = useState<FilenamePattern>("numbered");
  const [replace, setReplace] = useState(false);
  if (!open)
    return (
      <Button
        ref={trigger}
        variant="text"
        size="compact"
        onClick={() => setOpen(true)}
      >
        {tr("From filename")}
      </Button>
    );
  const matches = rows.flatMap((row) => {
    const next = fromFilename(row, pattern, replace);
    return next ? [{ row, next, keys: changedFields(row, next) }] : [];
  });
  const edits = matches.filter((pair) => pair.keys.length);
  const first = edits[0];
  return (
    <div className="filename-tool">
      <div className="metadata-tools">
        <select
          className="ui-input"
          ref={selector}
          aria-label={tr("Filename pattern")}
          value={pattern}
          onChange={(e) => {
            setPattern(e.target.value as FilenamePattern);
            setReplace(false);
          }}
        >
          {(Object.keys(filenamePatterns) as FilenamePattern[]).map((key) => (
            <option value={key} key={key}>
              {patternLabel(key)}
            </option>
          ))}
        </select>
        <Toggle
          checked={replace}
          onChange={(e) => setReplace(e.target.checked)}
        >
          {tr("Replace existing values")}
        </Toggle>
      </div>
      {first ? (
        <div className="filename-sample">
          <span>{first.row.path}</span>
          {first.keys.map((k) => (
            <div key={k}>
              <strong>{fields[k]}</strong> · {value(first.next, k)}
            </div>
          ))}
        </div>
      ) : (
        <p role="status">
          {matches.length ? tr("No changes") : tr("No matching filenames")}
        </p>
      )}
      <div className="metadata-tools">
        <Button
          size="compact"
          variant="text"
          onClick={() => {
            setOpen(false);
            setReplace(false);
          }}
        >
          {tr("Cancel")}
        </Button>
        <Button
          size="compact"
          disabled={!edits.length}
          onClick={() => {
            apply(new Map(edits.map(({ next }) => [next.id, next])));
            setOpen(false);
            setReplace(false);
          }}
        >
          {edits.length === 1
            ? tr("Apply to one track")
            : edits.length
              ? message("Apply to {0} tracks", edits.length)
              : tr("Apply")}
        </Button>
      </div>
    </div>
  );
}
