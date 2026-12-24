import React, { useState } from "react";
import { CircleCommands, type CommandRow } from "./CircleCommands";
import { FieldSection } from "./FieldSection";
import { NewExitField } from "./NewExitField";

const NOTHING = () => {};

/**
 * DanyWhere: what the field at a circle holds, one `FieldSection` each: a
 * new exit from it on a key (`NewExitField`; none where the picture shows
 * another workflow than the one that is changed, `sameWorkflow.ts`), and
 * last the commands from outside (`CircleCommands`).
 */
export const CircleField: React.FC<
  Omit<React.ComponentProps<typeof NewExitField>, "by"> & {
    takesKeys: boolean;
    commandsOpen: readonly CommandRow[];
    onCommandsOpen: (open: CommandRow[]) => void;
  }
> = ({ takesKeys, commandsOpen, onCommandsOpen, ...props }) => {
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
  return (
    <div className="space-y-2" data-testid="workflow-circle">
      {takesKeys && (
        <FieldSection>
          <NewExitField {...props} {...pickingFor("key")} by="key" />
        </FieldSection>
      )}
      <CircleCommands
        {...props}
        {...pickingFor("command")}
        open={commandsOpen}
        onOpen={onCommandsOpen}
      />
    </div>
  );
};
