import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { LeadsTo, type FieldProps } from "./BoxField";
import { phaseOfCircle } from "./circleFacts";
import { circleName, exitName } from "./circleNames";
import { FormRow } from "./FormRow";
import { HeldInstead } from "./HeldInstead";
import { hasBegun, newExitDraft } from "./newExitDrafts";
import { NewStatePart } from "./NewStatePart";
import { TakesFromTyping } from "./TakesFromTyping";
import {
  COMMANDS,
  commandAsTyped,
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** A new circle's place-holder in one change (`Target::New`). */
const NEW = "new";

/** A new exit as far as it is chosen: the values of its form. */
interface NewExit {
  from: string;
  on: string;
  keys: string;
  command: string;
  to: string;
  like: string;
  backKeys: string;
  backLike: string;
}

/** An exit just added, by which its box is found in the next picture. */
export interface AddedExit {
  from: number[];
  on: string;
  key: string;
}

const targetOf = (value: string): WorkflowTarget =>
  value === NEW ? { new: 0 } : { circle: Number(value) };

/**
 * DanyWhere: in the field at a circle, a new exit from it: by a key (its
 * press, its release, the hold time) where a recording runs (elsewhere the
 * keys are `StateExitField`'s), or by a command from outside in the row of
 * those (`CircleCommands`), to a circle or a new one with its way back,
 * doing nothing or what an exit of that circle does. Opened with the
 * mouse, a click on a circle in the picture says where it leads once its key
 * is chosen. What is chosen and not added stays with the profile it was
 * chosen in.
 */
export const NewExitField: React.FC<
  FieldProps & {
    circle: DrawnCircle;
    by: "key" | "command";
    /** Whether the picture is asked for the target once the key is chosen:
     * where the field was opened with the mouse. */
    asksPicture: boolean;
    onAdded: (added: AddedExit) => void;
  }
> = ({
  circle,
  by,
  asksPicture,
  editing,
  drawn,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
  onClose,
  onAdded,
}) => {
  const { t } = useTranslation();
  const circles = circle.circles;
  // A command does and leads where the circle's other one does, else what an
  // end out of the circle does: anything else is chosen, not the rule.
  const there = editing.exits.filter((exit) => exit.from === (circles[0] ?? 0));
  const commands = there.filter((exit) => exit.on === "command");
  const model =
    by === "command"
      ? (commands[0] ??
        there.find((exit) => exit.end !== null && exit.to === 0))
      : undefined;
  const fresh: NewExit = {
    from: String(circles[0] ?? 0),
    on: by === "command" ? "command" : "press",
    keys: "",
    command:
      COMMANDS.find((name) => !commands.some((exit) => exit.keys === name)) ??
      COMMANDS[0],
    to: String(model?.to ?? 0),
    like: model?.id ?? "",
    backKeys: "",
    backLike: "",
  };
  const [form, setForm] = useScopedDraft<NewExit>(
    newExitDraft(circles, by),
    fresh,
    {
      // The way back shows only with a new circle.
      unsaved: (form) =>
        hasBegun(
          form.to === NEW ? form : { ...form, backKeys: "", backLike: "" },
          fresh,
        ),
    },
  );
  const { from, on, keys, command, to, like, backKeys, backLike } = form;
  const put = (part: Partial<NewExit>) =>
    setForm((now) => ({ ...now, ...part }));

  useEffect(() => {
    onTarget(
      picking
        ? (circle) => {
            put({ to: String(circle) });
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  const optionsFor = (of: readonly number[], after: "to" | "from") =>
    of.map((c) => ({
      value: String(c),
      label: circleName(c, drawn, t, after),
    }));
  const isIdle = (c: number) => phaseOfCircle(editing, c) === "idle";
  const fromCircles = circles.includes(Number(from)) ? circles : [Number(from)];
  const doesOptions = [
    { value: "", label: t("settings.workflow.edit.doesNothing") },
    ...editing.exits
      .filter(
        (exit) =>
          exit.from === Number(from) &&
          Array.isArray(exit.steps) &&
          exit.steps.length > 0,
      )
      .map((exit) => ({ value: exit.id, label: exitName(exit, drawn, os, t) })),
  ];
  const stepsLike = (id: string) =>
    editing.exits.find((exit) => exit.id === id)?.steps ?? [];
  const eventKeys = on === "command" ? command : keys;
  const ready =
    (on === "command" || keys !== "") && (to !== NEW || backKeys !== "");
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => {
    setForm(fresh);
    onClose();
  };

  const add = async () => {
    const edits: WorkflowEdit[] = fromCircles.map((circle) => ({
      op: "add_exit",
      from: { circle },
      on,
      keys: eventKeys,
      to: targetOf(to),
      steps: like ? stepsLike(like) : [],
      like: like || null,
    }));
    if (to === NEW)
      edits.push({
        op: "add_exit",
        from: { new: 0 },
        on: "press",
        keys: backKeys,
        to: { circle: 0 },
        steps: backLike ? stepsLike(backLike) : [],
        like: backLike || null,
      });
    if (!(await onEdit(several(edits)))) return;
    onAdded({ from: fromCircles, on, key: eventKeys });
    over();
  };

  return (
    <div
      className="space-y-2"
      data-testid={by === "command" ? "workflow-add-command" : "workflow-add"}
    >
      {on === "command" ? (
        <FormRow label={t("settings.workflow.edit.command")}>
          <Dropdown
            ariaLabel={t("settings.workflow.edit.command")}
            compact
            options={COMMANDS.map((value) => ({
              value,
              label: commandAsTyped(value),
            }))}
            selectedValue={command}
            onSelect={(value) => put({ command: value })}
          />
        </FormRow>
      ) : (
        <FormRow
          grouped
          label={
            keys
              ? t("settings.workflow.edit.key", {
                  keys: formatKeyCombination(keys, os, t),
                })
              : t("settings.workflow.edit.noKeyYet")
          }
        >
          <AddKeyButton
            // Only at rest a letter alone could never be typed again.
            captureId={(now) =>
              `${from === "0" ? "workflow" : "workflow_state"}:new:${now}`
            }
            label={t("settings.workflow.edit.chooseKey")}
            pressKeys={t("settings.workflow.edit.pressKeys")}
            onAdd={(captured) => {
              // The next thing to say is where it leads.
              if (asksPicture && !keys && to === fresh.to) onPicking(true);
              put({ keys: captured });
            }}
            onCapturingChange={onCapturing}
          />
        </FormRow>
      )}
      {by === "key" && from !== "0" && <TakesFromTyping keys={keys} os={os} />}
      {by === "key" && (
        <FormRow label={t("settings.workflow.edit.event")}>
          <Dropdown
            ariaLabel={t("settings.workflow.edit.newEvent")}
            compact
            options={["press", "release", "time"].map((value) => ({
              value,
              label: t(`settings.workflow.edit.events.${value}`),
            }))}
            selectedValue={on}
            onSelect={(value) => put({ on: value })}
          />
        </FormRow>
      )}
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={[
          ...optionsFor(editing.circles, "to"),
          { value: NEW, label: t("settings.workflow.edit.newCircle") },
        ]}
        selected={to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      {to !== NEW && by === "key" && on === "press" && keys !== "" && (
        <HeldInstead
          editing={editing}
          drawn={drawn}
          os={os}
          circle={Number(to)}
          from={Number(from)}
          keys={keys}
          onInstead={(free) => put({ to: String(free) })}
        />
      )}
      {to === NEW && (
        <NewStatePart>
          {!backKeys && (
            <p className="text-ink-2" role="status">
              {t("settings.workflow.edit.newCircleWaits")}
            </p>
          )}
          <FormRow
            grouped
            label={
              backKeys
                ? t("settings.workflow.edit.backKey", {
                    keys: formatKeyCombination(backKeys, os, t),
                  })
                : t("settings.workflow.edit.noBackKeyYet")
            }
          >
            <AddKeyButton
              captureId={(now) => `workflow_state:back:${now}`}
              label={t(
                backKeys
                  ? "settings.workflow.edit.chooseOtherKey"
                  : "settings.workflow.edit.chooseKey",
              )}
              pressKeys={t("settings.workflow.edit.pressKeys")}
              onAdd={(captured) => put({ backKeys: captured })}
              onCapturingChange={onCapturing}
            />
          </FormRow>
          <TakesFromTyping keys={backKeys} os={os} />
          <FormRow label={t("settings.workflow.edit.backDoes")}>
            <Dropdown
              ariaLabel={t("settings.workflow.edit.backDoes")}
              compact
              options={doesOptions}
              selectedValue={backLike}
              onSelect={(value) => put({ backLike: value })}
            />
          </FormRow>
        </NewStatePart>
      )}
      <FormRow label={t("settings.workflow.edit.does")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.does")}
          compact
          options={doesOptions}
          selectedValue={like}
          onSelect={(value) => put({ like: value })}
        />
      </FormRow>
      <FormRow label={t("settings.workflow.edit.from")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.from")}
          compact
          // Out of a circle of the other kind it is another form's.
          options={optionsFor(
            editing.circles.filter((c) => isIdle(c) === isIdle(circles[0])),
            "from",
          )}
          selectedValue={from}
          onSelect={(value) => put({ from: value, like: "", backLike: "" })}
        />
      </FormRow>
      <div className="flex gap-2">
        <Button size="sm" disabled={!ready} onClick={() => void add()}>
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={over}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </div>
    </div>
  );
};
