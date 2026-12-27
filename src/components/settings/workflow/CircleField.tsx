import React, { useState } from "react";
import { CircleCommands, type CommandRow } from "./CircleCommands";
import { CircleNameField } from "./CircleNameField";
import { FieldSection } from "./FieldSection";
import { isIdle } from "./newExitDrafts";
import { NewExitField } from "./NewExitField";
import { ReadyToFill } from "./ReadyToFill";
import { StateExitField } from "./StateExitField";

const NOTHING = () => {};

/**
 * DanyWhere: what the field at a circle holds, one `FieldSection` each: its
 * name (rest has none of its own), a new exit from it on a key, out of a
 * circle without a recording `StateExitField`, else `NewExitField`, and last
 * the commands from outside (`CircleCommands`).
 */
export const CircleField: React.FC<
  Omit<React.ComponentProps<typeof NewExitField>, "by"> & {
    /** Opened to add an exit: the form for it has the focus. */
    adding: boolean;
    commandsOpen: readonly CommandRow[];
    onCommandsOpen: (open: CommandRow[]) => void;
  }
> = ({ adding, commandsOpen, onCommandsOpen, ...props }) => {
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
  const { circle, editing } = props;
  return (
    <div className="space-y-2" data-testid="workflow-circle">
      {circle.number !== 0 && (
        <FieldSection>
          <CircleNameField
            editing={editing}
            circles={circle.circles}
            onEdit={props.onEdit}
          />
        </FieldSection>
      )}
      <FieldSection>
        <ReadyToFill now={adding}>
          {isIdle(editing, circle) ? (
            <StateExitField {...props} {...pickingFor("key")} />
          ) : (
            <NewExitField {...props} {...pickingFor("key")} by="key" />
          )}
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
