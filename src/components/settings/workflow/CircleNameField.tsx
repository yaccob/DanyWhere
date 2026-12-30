import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { useDraft } from "@/hooks/useDraft";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Input } from "../../ui/Input";
import { CIRCLE_NAME_MAX, nameOfCircle } from "./circleFacts";
import { several, type WorkflowEdit } from "./workflowEdits";

/**
 * DanyWhere: the name of a circle in the field at it: it stands at the
 * circle in the picture, and, where no recording runs in it, in the overlay
 * and the tray while it applies. Emptied, the circle has its number again.
 * Stored once the field is left; for every circle of the workflow the one
 * of the picture stands for.
 */
export const CircleNameField: React.FC<{
  editing: WorkflowEditing;
  circle: DrawnCircle;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ editing, circle: { circles, phase }, onEdit }) => {
  const { t } = useTranslation();
  const id = useId();
  const names = circles.map((circle) => nameOfCircle(editing, circle));
  const stored = names.find((name) => name !== null) ?? "";
  const { draft, type, put, back, isTyped } = useDraft(stored, editing);

  /** Whether the text shown was stored since the field opened. */
  const [isStored, setStored] = useState(false);

  const store = () => {
    if (!isTyped()) return;
    const name = draft.trim();
    if (name === stored) {
      back();
      return;
    }
    put(name);
    void onEdit(
      several(
        circles.map((circle) => ({
          op: "set_circle_name",
          circle: { circle },
          name: name || null,
        })),
      ),
    ).then((done) => {
      // Not stored, the field shows what is.
      if (!done) back();
      setStored(done);
    });
  };
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id}>{t("settings.workflow.possible.nameHere")}</label>
      <Input
        id={id}
        variant="compact"
        data-saves-on-blur
        aria-describedby={`${id}-where`}
        maxLength={CIRCLE_NAME_MAX}
        value={draft}
        onChange={(event) => {
          type(event.target.value);
          setStored(false);
        }}
        onBlur={store}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.nativeEvent.isComposing) store();
        }}
      />
      <p id={`${id}-where`} className="text-xs text-ink-3">
        {t(
          phase === "idle"
            ? "settings.workflow.edit.circleNameShown"
            : "settings.workflow.edit.circleNameInPicture",
        )}
      </p>
      <p role="status" className="text-xs text-ink-2">
        {draft.trim() !== stored
          ? t("settings.workflow.possible.nameWaits")
          : isStored && t("settings.workflow.possible.nameStored")}
      </p>
    </div>
  );
};
