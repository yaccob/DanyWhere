import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { CircleCommands, type CommandRow } from "./CircleCommands";
import { CircleNameField } from "./CircleNameField";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import type { NewExitProps } from "./NewCommandField";
import { ReadyToFill } from "./ReadyToFill";
import { StateExitField } from "./StateExitField";
import { WarningSign } from "./WarningSign";

const NOTHING = () => {};

/**
 * DanyWhere: what the field at a circle holds: that no key ends a recording
 * there with its text, where none does, and then one `FieldSection` each: its
 * name (rest has none of its own; opened to add an exit the field holds no
 * renaming), a new exit from it on a key
 * (`StateExitField`), and last the commands from outside (`CircleCommands`).
 */
export const CircleField: React.FC<
<<<<<<< HEAD
  NewExitProps & {
=======
  Omit<React.ComponentProps<typeof NewExitField>, "by"> & {
    /** Opened to add an exit: the form for it has the focus. */
    adding: boolean;
>>>>>>> 629ad34b9
    /** That no key ends the recording here with its text; null: one does. */
    warning: string | null;
    /** Opened to add an exit: the form for it has the focus. */
    adding: boolean;
    /** Opens another part of the picture in the place of this one. */
    onOpen: (part: Chosen) => void;
    commandsOpen: readonly CommandRow[];
    onCommandsOpen: (open: CommandRow[]) => void;
  }
<<<<<<< HEAD
> = ({ warning, adding, onOpen, commandsOpen, onCommandsOpen, ...props }) => {
=======
> = ({ adding, warning, commandsOpen, onCommandsOpen, ...props }) => {
>>>>>>> 629ad34b9
  // Two forms can ask the picture for a target; the click is the one's that
  // asked.
  const [asking, setAsking] = useState<"key" | "command">("key");
  const pickingFor = (by: "key" | "command") => ({
    picking: props.picking && asking === by,
    onPicking: (picking: boolean) => {
      setAsking(by);
      props.onPicking(picking);
    },
    onTarget: asking === by ? props.onTarget : NOTHING,
  });
  const { t } = useTranslation();
  const { circle, editing } = props;
  return (
    <div className="space-y-2" data-testid="workflow-circle">
      {warning && (
        <p data-testid="workflow-without-end">
          <WarningSign /> {warning}
        </p>
      )}
      {circle.number !== 0 && !adding && (
        <FieldSection>
          <CircleNameField
            editing={editing}
            circles={circle.circles}
            onEdit={props.onEdit}
          />
        </FieldSection>
      )}
      <FieldSection
        title={adding ? undefined : t("settings.workflow.edit.add")}
      >
        <ReadyToFill now={adding}>
          <StateExitField {...props} {...pickingFor("key")} onOpen={onOpen} />
        </ReadyToFill>
      </FieldSection>
      <CircleCommands
        {...props}
        {...pickingFor("command")}
        open={commandsOpen}
        onOpen={onCommandsOpen}
      />
    </div>
  );
};
