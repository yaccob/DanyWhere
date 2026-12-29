import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { BackToRest } from "./BackToRest";
import { BoxesToState } from "./BoxesToState";
import { CircleCommands, type CommandRow } from "./CircleCommands";
import { CircleNameField } from "./CircleNameField";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { KeysOfState } from "./KeysOfState";
import type { NewExitProps } from "./NewCommandField";
import { ReadyToFill } from "./ReadyToFill";
import { StateExitField, type Releasing } from "./StateExitField";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { WarningSign } from "./WarningSign";

const NOTHING = () => {};

/**
 * DanyWhere: what the field at a circle holds: that no key ends a recording
 * there with its text, where none does, and then one `FieldSection` each: the
 * keys it has (`KeysOfState`; not while one is being added), its name (rest has none of its own; opened to add an exit the field holds no
 * renaming), a new exit from it on a key
 * (`StateExitField`), how the state goes (`BoxesToState`; first of all where
 * no key is left in it), and last the
 * commands from outside (`CircleCommands`).
 */
export const CircleField: React.FC<
  NewExitProps & {
    /** What the page warns of here (`warningSentence`); null: nothing. */
    warning: string | null;
    /** It asks for an exit that leads back to rest (`asksForRest`). */
    toRest: boolean;
    /** The workflow is in this state and no key leads out of it: the way back
     * to rest stands here. */
    stuck: boolean;
    /** Opened to add an exit: the form for it has the focus. */
    adding: boolean;
    /** That exit is the release of a key (`StateExitField`). */
    releasing?: Releasing | null;
    /** Closes the field without an exit added (`StateExitField`). */
    onCancel: () => void;
    /** Opens another part of the picture in the place of this one. */
    onOpen: (part: Chosen) => void;
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    commandsOpen: readonly CommandRow[];
    onCommandsOpen: (open: CommandRow[]) => void;
  }
> = ({
  warning,
  toRest,
  stuck,
  adding,
  releasing = null,
  onCancel,
  onOpen,
  prompts,
  valueWords,
  commandsOpen,
  onCommandsOpen,
  ...props
}) => {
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
  // With no key left in it, that it goes is likelier than that it gets one.
  const bare =
    !adding && !editing.exits.some(({ from }) => circle.circles.includes(from));
  const goes = circle.number !== 0 && !adding && (
    <BoxesToState
      circle={circle}
      drawn={props.drawn}
      editing={editing}
      scope={props.scope}
      os={props.os}
      onOpen={onOpen}
    />
  );
  return (
    <div className="space-y-2" data-testid="workflow-circle">
      {warning && (
        <p data-testid="workflow-without-end">
          <WarningSign /> {warning}
        </p>
      )}
      {stuck && <BackToRest />}
      {bare && goes}
      {!adding && (
        <KeysOfState
          circle={circle}
          drawn={props.drawn}
          editing={editing}
          os={props.os}
          prompts={prompts}
          valueWords={valueWords}
          onOpen={onOpen}
          onEdit={props.onEdit}
        />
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
          <StateExitField
            {...props}
            {...pickingFor("key")}
            toRest={toRest}
            noKey={bare}
            releasing={releasing}
            valueWords={valueWords}
            onCancel={onCancel}
            onOpen={onOpen}
          />
        </ReadyToFill>
      </FieldSection>
      {!bare && goes}
      <CircleCommands
        {...props}
        {...pickingFor("command")}
        open={commandsOpen}
        onOpen={onCommandsOpen}
      />
    </div>
  );
};
