import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit } from "@/bindings";
import { Dropdown } from "../../ui/Dropdown";
import { PIECE_AFTER } from "./defaultsTable";
import { K } from "./WorkflowDefaults";
import type { WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

type PiecesOverride = {
  text?: { along?: boolean; after?: string };
  context?: { along?: boolean; after?: string };
};

/** DanyWhere: what becomes of the pieces at an exit where it differs from
 * the workflow's defaults, for its whole end (`set_pieces_of_end`). */
export const ExitPieces: React.FC<{
  exit: EditableExit;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ exit, onEdit }) => {
  const { t } = useTranslation();
  const pieces: PiecesOverride =
    exit.pieces && typeof exit.pieces === "object"
      ? (exit.pieces as PiecesOverride)
      : {};
  const setPieces = (
    kind: "text" | "context",
    part: "along" | "after",
    chosen: unknown,
  ) => {
    const next: PiecesOverride = structuredClone(pieces);
    const rule = { ...(next[kind] ?? {}) };
    if (chosen === null) delete rule[part];
    else (rule as Record<string, unknown>)[part] = chosen;
    if (Object.keys(rule).length) next[kind] = rule;
    else delete next[kind];
    void onEdit({
      op: "set_pieces_of_end",
      exit: exit.id,
      pieces: Object.keys(next).length ? next : null,
    });
  };
  return (
    <div className="space-y-1" data-testid="exit-pieces">
      <p className="font-semibold">{t(`${B}.piecesTitle`)}</p>
      {Object.keys(pieces).length === 0 && (
        <p className="text-ink-2">{t(`${B}.piecesAsDefaults`)}</p>
      )}
      {(["text", "context"] as const).map((kind) =>
        (["along", "after"] as const).map((part) => {
          const label = t(
            `${K}.labels.${kind}${part === "along" ? "Along" : "After"}`,
          );
          const held = pieces[kind]?.[part];
          const options = [
            { value: "null", label: t(`${B}.asWorkflow`) },
            ...(part === "along"
              ? [true, false].map((on) => ({
                  value: JSON.stringify(on),
                  label: t(`${B}.${on ? "on" : "off"}`),
                }))
              : PIECE_AFTER.map((after) => ({
                  value: JSON.stringify(after),
                  label: t(`${K}.after.${after}`),
                }))),
          ];
          return (
            <div
              key={`${kind} ${part}`}
              className="flex flex-wrap items-center gap-x-2 gap-y-1"
            >
              <span>{label}</span>
              <Dropdown
                ariaLabel={label}
                compact
                options={options}
                selectedValue={
                  held === undefined ? "null" : JSON.stringify(held)
                }
                onSelect={(chosen) => setPieces(kind, part, JSON.parse(chosen))}
              />
            </div>
          );
        }),
      )}
    </div>
  );
};
