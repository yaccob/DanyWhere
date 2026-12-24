import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { useDraft } from "@/hooks/useDraft";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { BoxSteps } from "./BoxSteps";
import { circleName } from "./circleNames";
import { EntryName } from "./EntryName";
import { ExitPieces } from "./ExitPieces";
import { several, type WorkflowEdit } from "./workflowEdits";

/** What the field of a box or a circle takes from the page. */
export interface FieldProps {
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** Whether a click on a circle in the picture chooses where it leads. */
  picking: boolean;
  onPicking: (picking: boolean) => void;
  /** Tells the page what to do with a circle clicked while picking. */
  onTarget: (take: ((circle: number) => void) | null) => void;
  /** A field in it records a key, or no longer does. */
  onCapturing: (capturing: boolean) => void;
  onClose: () => void;
}

/** What of a box's field is opened: the steps, by their place, and the
 * part one needs less often. */
export interface Opened {
  steps: number[];
  more: boolean;
}

/** Where an exit leads: the list, and the way to click it in the picture. */
export const LeadsTo: React.FC<{
  ariaLabel: string;
  options: { value: string; label: string }[];
  selected: string;
  onSelect: (value: string) => void;
  onPick: () => void;
}> = ({ ariaLabel, options, selected, onSelect, onPick }) => {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
      <span>{t("settings.workflow.edit.target")}</span>
      <Dropdown
        ariaLabel={ariaLabel}
        compact
        options={options}
        selectedValue={selected}
        onSelect={onSelect}
      />
      <Button variant="secondary" size="sm" onClick={onPick}>
        {t("settings.workflow.edit.pickTarget")}
      </Button>
    </div>
  );
};

/**
 * DanyWhere: what the field at a box changes, for every exit the box stands
 * for: its key first, then its steps, where it leads and its removal; below
 * "More" its event, its own hold time, the name of the shortcut it ends as,
 * the steps that stand in no box and what becomes of the pieces at it. It
 * only calls the core's operations (`edit_workflow`), which check and store
 * each change.
 */
export const BoxField: React.FC<
  FieldProps & {
    box: DrawnBox;
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    opened: Opened;
    onOpened: (opened: Opened) => void;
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
  prompts,
  valueWords,
  opened,
  onOpened,
}) => {
  const { t } = useTranslation();
  const settings = useSettingsStore((s) => s.settings);
  const exits = editing.exits.filter((exit) => box.exits.includes(exit.id));
  const first = exits[0];
  const ownMs = first?.ms == null ? "" : String(first.ms);
  const own = useDraft(ownMs, editing);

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
    if (done) onPicking(false);
  };
  useEffect(() => {
    onTarget(picking ? (circle) => void lead(circle) : null);
    return () => onTarget(null);
  });

  if (!first)
    return (
      <p className="text-ink-2" data-testid="workflow-box">
        {t("settings.workflow.edit.notAnExit")}
      </p>
    );

  const key = formatKeyCombination(first.keys ?? "", os, t);
  const steps = (only: "seen" | "unseen") => (
    <BoxSteps
      exit={first}
      only={only}
      drawn={box.steps}
      sameEnd={
        first.end === null
          ? 1
          : editing.exits.filter((exit) => exit.end === first.end).length
      }
      parameters={editing.parameters}
      prompts={prompts}
      valueWords={valueWords}
      scope={scope}
      os={os}
      opened={opened.steps}
      onOpened={(next) => onOpened({ ...opened, steps: next })}
      onEdit={onEdit}
      onCapturing={onCapturing}
    />
  );
  return (
    <div className="space-y-2" data-testid="workflow-box">
      {first.keys && (
        <AddKeyButton
          captureId={(now) => `workflow:${first.id}:${now}`}
          label={key}
          name={t("settings.workflow.box.ownValue", {
            name: t("settings.workflow.edit.changeKey"),
            value: key,
          })}
          pressKeys={t("settings.workflow.edit.pressKeys")}
          onAdd={async (keys) => {
            await onEdit({ op: "rename_key", from: first.keys!, to: keys });
          }}
          onCapturingChange={onCapturing}
        />
      )}
      {steps("seen")}
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.target")}
        options={editing.circles.map((circle) => ({
          value: String(circle),
          label: circleName(circle, drawn, t),
        }))}
        selected={String(first.to)}
        onSelect={(value) => void lead(Number(value))}
        onPick={() => onPicking(true)}
      />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={() =>
            void onEdit(
              several(
                exits.map((exit) => ({ op: "remove_exit", exit: exit.id })),
              ),
            ).then((done) => {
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
        <div
          className="space-y-2 border-t border-line pt-2"
          data-testid="workflow-more"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span>{t("settings.workflow.edit.event")}</span>
            <Dropdown
              ariaLabel={t("settings.workflow.edit.event")}
              compact
              options={["press", "release", "time"].map((on) => ({
                value: on,
                label: t(`settings.workflow.edit.events.${on}`),
              }))}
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
          {first.on === "time" && (
            <div className="flex flex-wrap items-center gap-2">
              <label htmlFor={`own-ms-${first.id}`}>
                {t("settings.workflow.edit.ownMs")}
              </label>
              <input
                id={`own-ms-${first.id}`}
                type="number"
                min={50}
                max={3000}
                step={10}
                className="w-24 px-2 py-1 rounded border border-line bg-transparent"
                value={own.draft}
                onChange={(event) => own.type(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") event.currentTarget.blur();
                }}
                onBlur={() => {
                  own.put(own.draft);
                  const ms = own.draft.trim() === "" ? null : Number(own.draft);
                  if (ms === first.ms) return;
                  void onEdit(
                    several(
                      exits.map((exit) => ({
                        op: "set_exit_ms",
                        exit: exit.id,
                        ms,
                      })),
                    ),
                  ).then((done) => {
                    // Not stored, the field shows what is.
                    if (!done) own.back();
                  });
                }}
              />
            </div>
          )}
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
          {first.end !== null && <ExitPieces exit={first} onEdit={onEdit} />}
        </div>
      )}
    </div>
  );
};
