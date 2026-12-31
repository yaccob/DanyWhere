import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "../../ui/Button";
import { AddRelease } from "./AddRelease";
import { BoxesToState } from "./BoxesToState";
import { CircleCommands, type CommandRow } from "./CircleCommands";
import { CircleNameField } from "./CircleNameField";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { KeysOfState } from "./KeysOfState";
import type { NewExitProps } from "./NewCommandField";
import type { LacksAt } from "./notRunning";
import { standsHere } from "./pictureSentence";
import { ReadyToFill } from "./ReadyToFill";
import { StateExitField, type Releasing } from "./StateExitField";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { StoppedElsewhere } from "./StoppedElsewhere";

const NOTHING = () => {};

/** That the state stands elsewhere in the picture too, and what tells the two
 * apart: a new transition is one of the state, so it stands at each where its
 * key can do that. */
const DrawnElsewhere: React.FC<
  Pick<NewExitProps, "circle" | "drawn" | "os">
> = ({ circle, drawn, os }) => {
  const { t, i18n } = useTranslation();
  const others = drawn.states.filter(
    ({ id, circles }) =>
      id !== circle.id && circles.some((one) => circle.circles.includes(one)),
  );
  if (others.length === 0) return null;
  return (
    <p className="text-ink-2" data-testid="workflow-same-state">
      {t("settings.workflow.form.sameState", {
        numbers: new Intl.ListFormat(i18n.language).format(
          others.map(({ number }) => String(number)),
        ),
        here: [
          ...standsHere(circle, os, t),
          ...(circle.held.length
            ? []
            : [t("settings.workflow.form.noKeyHeld")]),
        ].join(t("settings.workflow.steps.separator")),
      })}
    </p>
  );
};

/**
 * DanyWhere: what the field at a circle holds: one `FieldSection` each: the
 * boxes elsewhere that don't run for want of something here
 * (`StoppedElsewhere`), the keys it has (`KeysOfState`; both not while one is
 * being added), its name (rest has none of its own; opened to add an exit the
 * field holds no renaming), the button for a new box from it, whose form then takes its place
 * (`StateExitField`), how the state goes (`BoxesToState`; first of all where
 * no key is left in it), and last the
 * commands from outside (`CircleCommands`).
 */
export const CircleField: React.FC<
  NewExitProps & {
    /** Opened to add an exit: the form for it has the focus. */
    adding: boolean;
    /** That exit is the release of a key (`StateExitField`). */
    releasing?: Releasing | null;
    /** Opens a new box here (`null`), or the one where that key is let go of. */
    onAdd: (release: Releasing | null) => void;
    /** Closes the field without an exit added (`StateExitField`). */
    onCancel: () => void;
    /** Opens another part of the picture in the place of this one. */
    onOpen: (part: Chosen) => void;
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    /** What a command from outside lacks to run (`lacksIn`). */
    lacksAt: LacksAt;
    commandsOpen: readonly CommandRow[];
    onCommandsOpen: (open: CommandRow[]) => void;
    /** Opened by "Delete Box": the exits that didn't run before that. */
    stoppedBefore: ReadonlySet<string> | null;
    /** Takes the last change back; null where there is none. */
    onUndo: (() => void) | null;
  }
> = ({
  adding,
  releasing = null,
  onAdd,
  onCancel,
  onOpen,
  prompts,
  valueWords,
  lacksAt,
  commandsOpen,
  onCommandsOpen,
  stoppedBefore,
  onUndo,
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
      <DrawnElsewhere circle={circle} drawn={props.drawn} os={props.os} />
      {!adding && (
        <StoppedElsewhere
          circle={circle}
          drawn={props.drawn}
          editing={editing}
          scope={props.scope}
          os={props.os}
          before={stoppedBefore}
          onOpen={onOpen}
        />
      )}
      {!adding && (
        <AddRelease
          circle={circle}
          drawn={props.drawn}
          os={props.os}
          onAddRelease={(_, keys) => onAdd({ keys })}
        />
      )}
      {bare && goes}
      {!adding && (
        <KeysOfState
          circle={circle}
          drawn={props.drawn}
          editing={editing}
          scope={props.scope}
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
            circle={circle}
            onEdit={props.onEdit}
          />
        </FieldSection>
      )}
      {adding ? (
        <FieldSection>
          <ReadyToFill now>
            <StateExitField
              {...props}
              {...pickingFor("key")}
              releasing={releasing}
              valueWords={valueWords}
              onCancel={onCancel}
              onOpen={onOpen}
            />
          </ReadyToFill>
        </FieldSection>
      ) : (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            size="sm"
            className="flex max-w-full items-center gap-1 text-start"
            onClick={() => onAdd(null)}
          >
            <Plus className="size-3.5 shrink-0" aria-hidden="true" />
            {t("settings.workflow.edit.add")}
          </Button>
          {onUndo && (
            <Button variant="secondary" size="sm" onClick={onUndo}>
              {t("settings.workflow.edit.undo")}
            </Button>
          )}
        </div>
      )}
      {!bare && goes}
      <CircleCommands
        {...props}
        {...pickingFor("command")}
        lacksAt={lacksAt}
        open={commandsOpen}
        onOpen={onCommandsOpen}
      />
    </div>
  );
};
