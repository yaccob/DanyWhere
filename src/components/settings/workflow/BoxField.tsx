import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type ValueWords } from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddFromBox } from "./AddFromBox";
import { isOther, keyInWords, toNamed, toOther } from "./anyOtherKey";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { BoxSteps } from "./BoxSteps";
import type { CommandRow } from "./CircleCommands";
import { canBeLedTo } from "./circleFacts";
import { stateOption } from "./circleNames";
import { EntryName } from "./EntryName";
import { ExitPieces } from "./ExitPieces";
import { HoldTime } from "./HoldTime";
import { FieldSection } from "./FieldSection";
import { HeldInstead } from "./HeldInstead";
import { landingOf } from "./landing";
import { LeadsTo } from "./LeadsTo";
import { OtherKeyChoice } from "./OtherKeyChoice";
import type { AddedExit } from "./NewCommandField";
import { downAfter, eventsOf, keysDownAt, surelyDownAt } from "./possibleHere";
import { otherWays, savedThere } from "./sharedEnd";
import { leadsSentence } from "./pictureSentence";
import { TakesFromTyping } from "./TakesFromTyping";
import { removal, several, type WorkflowEdit } from "./workflowEdits";

/** What the field of a box or a circle takes from the page. */
export interface FieldProps {
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  /** Makes a change; true where it went in, which the page says as `saved`
   * where that is more than that. */
  onEdit: (edit: WorkflowEdit, saved?: string) => Promise<boolean>;
  /** Whether a click on a circle in the picture chooses where it leads. */
  picking: boolean;
  onPicking: (picking: boolean) => void;
  /** Tells the page what to do with a circle clicked while picking. */
  onTarget: (take: ((circle: number) => void) | null) => void;
  /** A field in it records a key, or no longer does. */
  onCapturing: (capturing: boolean) => void;
  onClose: () => void;
}

/** What of a field is opened: at a box the steps, by their place, and the
 * part one needs less often, at a circle the rows of its commands. */
export interface Opened {
  steps: number[];
  more: boolean;
  commands: CommandRow[];
}

/**
 * DanyWhere: what the field at a box changes, for every exit the box stands
 * for: its key first, what is to be said of it alone, the hold time where it
 * waits for one, then its steps, where it leads, the way to a new exit there
 * (`AddFromBox`) and its removal; below "More" its event, the name of the
 * shortcut it ends as, the steps that stand in no box and what becomes of the
 * pieces at it. It only calls the core's operations (`edit_workflow`), which
 * check and store each change.
 */
export const BoxField: React.FC<
  FieldProps & {
    box: DrawnBox;
    /** What the program says of this box alone. */
    notes: string[];
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    opened: Opened;
    onOpened: (opened: Opened) => void;
    /** Opens the field at that circle to add an exit there. */
    onAdd: React.ComponentProps<typeof AddFromBox>["onAdd"];
    /** An action went in that leads to a new state with a key down: its
     * release is the next thing to add there. */
    onAdded: (added: AddedExit) => void;
  }
> = ({
  box,
  editing,
  drawn,
  scope,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
  onClose,
  notes,
  prompts,
  valueWords,
  opened,
  onOpened,
  onAdd,
  onAdded,
}) => {
  const { t, i18n } = useTranslation();
  const settings = useSettingsStore((s) => s.settings);
  const exits = editing.exits.filter((exit) => box.exits.includes(exit.id));
  const first = exits[0];

  // The circle it couldn't lead to, to name one that will do.
  const [turnedDown, setTurnedDown] = useState<number | null>(null);
  const lead = async (circle: number) => {
    const done = await onEdit(
      several(
        exits.map((exit) => ({
          op: "set_target",
          exit: exit.id,
          to: { circle },
        })),
      ),
    );
    // Refused, the field says why, and another circle may do.
    setTurnedDown(done ? null : circle);
    if (done) onPicking(false);
  };
  useEffect(() => {
    onTarget(picking ? (circle) => void lead(circle) : null);
    return () => onTarget(null);
  });

  if (!first)
    return (
      <div className="space-y-2" data-testid="workflow-box">
        <p className="text-ink-2">{t("settings.workflow.edit.notAnExit")}</p>
        <AddFromBox drawn={drawn} box={box} onAdd={onAdd} />
      </div>
    );

  const key = keyInWords(first.keys ?? "", os, t);
  const other = isOther(first.keys);
  const asOther = other ? null : toOther(editing, exits);
  /** The box is one of another kind of key from now on: another box. */
  const become = async (edit: WorkflowEdit, keys: string) => {
    if (await onEdit(edit))
      onAdded({ from: exits.map((exit) => exit.from), on: "press", key: keys });
  };
  // Its key changes wherever it is one; at rest a letter alone could never
  // be typed again.
  const atRest = editing.exits.some(
    (exit) => exit.from === 0 && exit.keys === first.keys,
  );
  const ways = otherWays(exits, editing, drawn, os, t, i18n.language);
  /** A change of the steps or pieces goes for the other ways too. */
  const onEditEnd = (edit: WorkflowEdit) =>
    onEdit(edit, savedThere(edit, first, ways, os, t, i18n.language));
  // Where one is once the key is up is said first; the state in between is
  // what the list changes.
  const landing = landingOf(drawn, box);
  const target = t(
    `settings.workflow.edit.${landing.whileDown === undefined ? "target" : "whileDown"}`,
  );
  const steps = (only: "seen" | "unseen") => (
    <BoxSteps
      exit={first}
      exits={exits}
      only={only}
      drawn={box.actions}
      ways={ways}
      editing={editing}
      picture={drawn}
      parameters={editing.parameters}
      prompts={prompts}
      valueWords={valueWords}
      scope={scope}
      os={os}
      opened={opened.steps}
      onOpened={(next) => onOpened({ ...opened, steps: next })}
      onEdit={onEditEnd}
      onCapturing={onCapturing}
      onAdded={onAdded}
    />
  );
  return (
    <div className="space-y-2" data-testid="workflow-box">
      {first.keys && (
        <AddKeyButton
          captureId={(now) =>
            `${atRest ? "workflow" : "workflow_state"}:${first.id}:${now}`
          }
          label={key}
          name={t("settings.workflow.box.ownValue", {
            name: t("settings.workflow.edit.changeKey"),
            value: key,
          })}
          pressKeys={t("settings.workflow.edit.pressKeys")}
          onAdd={async (keys) => {
            // Going up is heard of this one, so it is tapped.
            if (other) return become(toNamed(exits, keys), keys);
            await onEdit({ op: "rename_key", from: first.keys!, to: keys });
          }}
          onCapturingChange={onCapturing}
        />
      )}
      {first.keys && (
        <OtherKeyChoice
          os={os}
          chosen={other}
          why={asOther && "why" in asOther ? asOther.why : null}
          onChoose={() => {
            if (asOther && "edit" in asOther)
              void become(asOther.edit, OTHER_KEY);
          }}
        />
      )}
      {first.on === "press" && first.from !== 0 && first.keys && (
        <TakesFromTyping keys={first.keys} os={os} />
      )}
      {[...(box.muted ? [t("settings.workflow.greyBox")] : []), ...notes].map(
        (note) => (
          <p key={note} className="text-ink-2">
            {note}
          </p>
        ),
      )}
      {first.on === "time" && (
        <HoldTime editing={editing} exits={exits} onEdit={onEdit} />
      )}
      {steps("seen")}
      {landing.whileDown !== undefined && (
        <p data-testid="workflow-lands">
          {leadsSentence(landing.to, drawn, t)}
        </p>
      )}
      <LeadsTo
        label={target}
        ariaLabel={target}
        options={canBeLedTo(editing, first.to).map((circle) =>
          stateOption(circle, drawn, t),
        )}
        selected={String(first.to)}
        onSelect={(value) => void lead(Number(value))}
        onPick={() => onPicking(true)}
      />
      {turnedDown !== null && first.on === "press" && first.keys && (
        <HeldInstead
          editing={editing}
          drawn={drawn}
          os={os}
          circle={turnedDown}
          down={downAfter(
            surelyDownAt(editing, [first.from]),
            first.on,
            first.keys,
          )}
          onInstead={(free) => void lead(free)}
        />
      )}
      <AddFromBox drawn={drawn} box={box} onAdd={onAdd} />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={() =>
            void onEdit(removal(exits.map((exit) => exit.id))).then((done) => {
              if (done) onClose();
            })
          }
        >
          {t("settings.workflow.edit.remove")}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={opened.more}
          onClick={() => onOpened({ ...opened, more: !opened.more })}
        >
          {t("settings.workflow.edit.more")}
        </Button>
      </div>
      {opened.more && (
        <FieldSection testId="workflow-more">
          <div className="flex flex-wrap items-center gap-2">
            <span>{t("settings.workflow.edit.event")}</span>
            <Dropdown
              ariaLabel={t("settings.workflow.edit.event")}
              compact
              options={eventsOf(keysDownAt(editing, [first.from]), first).map(
                (on) => ({
                  value: on,
                  label: t(`settings.workflow.edit.events.${on}`),
                }),
              )}
              selectedValue={first.on}
              onSelect={(on) =>
                void onEdit(
                  several(
                    exits.map((exit) => ({
                      op: "set_event",
                      exit: exit.id,
                      on,
                      keys: exit.keys,
                    })),
                  ),
                )
              }
            />
          </div>
          {first.entry && (
            <EntryName
              entry={first.entry}
              scope={scope}
              values={
                (settings &&
                  scopeValues(settings as unknown as LayeredSettings, scope)) ??
                {}
              }
              os={os}
            />
          )}
          {steps("unseen")}
          {first.end !== null && <ExitPieces exit={first} onEdit={onEditEnd} />}
        </FieldSection>
      )}
    </div>
  );
};
