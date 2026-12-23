import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { useDraft } from "@/hooks/useDraft";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import type { Scope } from "@/lib/profileScope";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { BoxSteps } from "./BoxSteps";
import {
  commandAsTyped,
  NEW_EXIT_DRAFTS,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** What the person chose to change: a box of the picture, or a circle to
 * add an exit from. */
export type Chosen =
  | { kind: "box"; k: number }
  | { kind: "circle"; circles: number[] };

/** The commands from outside an exit can stand for (`model.rs`). */
const COMMANDS = ["toggle", "toggle_post_process"];
/** A new circle's place-holder in one change (`Target::New`). */
const NEW = "new";

interface Props {
  editing: WorkflowEditing;
  drawn: Drawn | null;
  os: OSType;
  chosen: Chosen | null;
  onChoose: (chosen: Chosen | null) => void;
  /** Whether a click on a circle in the picture sets the chosen box's
   * target. */
  picking: boolean;
  onPicking: (picking: boolean) => void;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** The layer the workflow is of, whose values a step's own values
   * differ from. */
  scope: Scope;
}

/** The circle of the workflow `circle` as the picture numbers it. */
export const circleName = (
  circle: number,
  drawn: Drawn | null,
  t: T,
): string => {
  if (circle === 0) return t("settings.workflow.edit.rest");
  const numbers = (drawn?.states ?? [])
    .filter((s) => s.circles.includes(circle))
    .map((s) => s.number);
  return numbers.length
    ? t("settings.workflow.list.circleNumber", { n: numbers.join(", ") })
    : t("settings.workflow.edit.circleNotDrawn", { n: circle });
};

/** An exit in words: its box, else its command. */
const exitName = (
  exit: EditableExit,
  drawn: Drawn | null,
  os: OSType,
  t: T,
): string => {
  if (exit.on === "command")
    return t("settings.workflow.edit.commandIn", {
      command: commandAsTyped(exit.keys ?? ""),
      circle: circleName(exit.from, drawn, t),
    });
  const box = drawn?.boxes.find((b) => b.exits.includes(exit.id));
  if (box)
    return box.text
      ? t("settings.workflow.edit.boxDoes", {
          event: box.event,
          does: box.text,
        })
      : box.event;
  return `${t(`settings.workflow.edit.events.${exit.on}`)} ${formatKeyCombination(exit.keys ?? "", os, t)}`;
};

const targetOf = (value: string): WorkflowTarget =>
  value === NEW ? { new: 0 } : { circle: Number(value) };

/**
 * DanyWhere: changing the workflow on the page "Workflow" (W10): a box's
 * key, event, hold time and target, an exit added or removed, the hold
 * time, the commands from outside. It only calls the core's operations
 * (`edit_workflow`), which check and store each change; it knows nothing
 * of how the picture is drawn beyond which box and circle were clicked.
 */
export const WorkflowEditor: React.FC<Props> = ({
  editing,
  drawn,
  os,
  chosen,
  onChoose,
  picking,
  onPicking,
  onEdit,
  scope,
}) => {
  const { t } = useTranslation();
  const id = useId();
  const hold = useDraft(String(editing.hold_ms));

  const circleOptions = (withNew: boolean) => [
    ...editing.circles.map((c) => ({
      value: String(c),
      label: circleName(c, drawn, t),
    })),
    ...(withNew
      ? [{ value: NEW, label: t("settings.workflow.edit.newCircle") }]
      : []),
  ];
  const exitsOf = (ids: string[]) =>
    editing.exits.filter((exit) => ids.includes(exit.id));
  const box: DrawnBox | undefined =
    chosen?.kind === "box"
      ? drawn?.boxes.find((b) => b.k === chosen.k)
      : undefined;
  const boxExits = box ? exitsOf(box.exits) : [];
  const first = boxExits[0];
  const several = (edits: WorkflowEdit[]): WorkflowEdit =>
    edits.length === 1 ? edits[0] : { op: "several", edits };

  const commitHold = () => {
    const ms = Number(hold.draft);
    if (hold.draft.trim() === "" || !Number.isFinite(ms)) {
      hold.put(String(editing.hold_ms));
      return;
    }
    hold.put(hold.draft);
    if (ms !== editing.hold_ms) void onEdit({ op: "set_hold_ms", ms });
  };

  const commands = editing.exits.filter((exit) => exit.on === "command");

  return (
    <div className="space-y-3 text-sm" data-testid="workflow-editor">
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2" htmlFor={`${id}-hold`}>
          {t("settings.workflow.edit.holdMs")}
        </label>
        <input
          id={`${id}-hold`}
          type="number"
          min={50}
          max={3000}
          step={10}
          className="w-24 px-2 py-1 rounded border border-line bg-transparent"
          value={hold.draft}
          onChange={(event) => hold.type(event.target.value)}
          onBlur={commitHold}
          onKeyDown={(event) => {
            if (event.key === "Enter") commitHold();
          }}
        />
      </div>

      {box && (
        <BoxPanel
          box={box}
          exits={boxExits}
          first={first}
          circleOptions={circleOptions(false)}
          os={os}
          picking={picking}
          onPicking={onPicking}
          onClose={() => onChoose(null)}
          onEdit={onEdit}
          several={several}
          drawn={drawn}
          editing={editing}
          scope={scope}
        />
      )}

      <AddExit
        key={chosen?.kind === "circle" ? chosen.circles.join(",") : "add"}
        editing={editing}
        os={os}
        chosen={chosen?.kind === "circle" ? chosen : null}
        circleOptions={circleOptions}
        exitName={(exit) => exitName(exit, drawn, os, t)}
        onEdit={onEdit}
        several={several}
      />

      <div className="space-y-1" data-testid="workflow-commands">
        <p className="font-semibold">{t("settings.workflow.edit.commands")}</p>
        {commands.length === 0 && (
          <p className="text-ink-3">{t("settings.workflow.edit.noCommands")}</p>
        )}
        <ul className="space-y-1">
          {commands.map((exit) => (
            <li key={exit.id} className="flex flex-wrap items-center gap-2">
              <span>
                {t("settings.workflow.edit.commandLine", {
                  circle: circleName(exit.from, drawn, t),
                  to: circleName(exit.to, drawn, t),
                })}
              </span>
              <Dropdown
                ariaLabel={t("settings.workflow.edit.commandOf", {
                  circle: circleName(exit.from, drawn, t),
                })}
                compact
                options={COMMANDS.map((command) => ({
                  value: command,
                  label: commandAsTyped(command),
                }))}
                selectedValue={exit.keys}
                onSelect={(command) =>
                  void onEdit({
                    op: "set_event",
                    exit: exit.id,
                    on: "command",
                    keys: command,
                  })
                }
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                  void onEdit({ op: "remove_exit", exit: exit.id })
                }
              >
                {t("settings.workflow.edit.removeCommand", {
                  command: commandAsTyped(exit.keys ?? ""),
                })}
              </Button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
};

/** The chosen box: its key, its event, its own hold time, its target and
 * its removal, for every exit it stands for. */
const BoxPanel: React.FC<{
  box: DrawnBox;
  exits: EditableExit[];
  first: EditableExit | undefined;
  circleOptions: { value: string; label: string }[];
  os: OSType;
  picking: boolean;
  onPicking: (picking: boolean) => void;
  onClose: () => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  several: (edits: WorkflowEdit[]) => WorkflowEdit;
  drawn: Drawn | null;
  editing: WorkflowEditing;
  scope: Scope;
}> = ({
  box,
  exits,
  first,
  circleOptions,
  os,
  picking,
  onPicking,
  onClose,
  onEdit,
  several,
  drawn,
  editing,
  scope,
}) => {
  const { t } = useTranslation();
  const own = useDraft(first?.ms == null ? "" : String(first.ms));
  const title = t("settings.workflow.edit.boxIn", {
    event: box.event,
    circle: t("settings.workflow.list.circleNumber", { n: box.from }),
  });
  return (
    <section
      className="space-y-2 rounded border border-line p-3"
      aria-label={title}
      data-testid="workflow-box"
    >
      <div className="flex items-center justify-between gap-2">
        <p className="font-semibold">{title}</p>
        <Button variant="secondary" size="sm" onClick={onClose}>
          {t("settings.workflow.edit.close")}
        </Button>
      </div>
      {box.text && <p className="text-ink-2">{box.text}</p>}
      {!first ? (
        <p className="text-ink-2">{t("settings.workflow.edit.notAnExit")}</p>
      ) : (
        <>
          {first.keys && first.on !== "command" && (
            <div className="flex flex-wrap items-center gap-2">
              <span>
                {t("settings.workflow.edit.key", {
                  keys: formatKeyCombination(first.keys, os, t),
                })}
              </span>
              <AddKeyButton
                captureId={(now) => `workflow:${first.id}:${now}`}
                label={t("settings.workflow.edit.changeKey")}
                pressKeys={t("settings.workflow.edit.pressKeys")}
                onAdd={async (keys) => {
                  await onEdit({
                    op: "rename_key",
                    from: first.keys!,
                    to: keys,
                  });
                }}
              />
            </div>
          )}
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
                onBlur={() => {
                  own.put(own.draft);
                  const value =
                    own.draft.trim() === "" ? null : Number(own.draft);
                  if (value === first.ms) return;
                  void onEdit(
                    several(
                      exits.map((exit) => ({
                        op: "set_exit_ms",
                        exit: exit.id,
                        ms: value,
                      })),
                    ),
                  );
                }}
              />
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <span>{t("settings.workflow.edit.target")}</span>
            <Dropdown
              ariaLabel={t("settings.workflow.edit.target")}
              compact
              options={circleOptions}
              selectedValue={String(first.to)}
              onSelect={(value) =>
                void onEdit(
                  several(
                    exits.map((exit) => ({
                      op: "set_target",
                      exit: exit.id,
                      to: targetOf(value),
                    })),
                  ),
                )
              }
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => onPicking(!picking)}
            >
              {picking
                ? t("settings.workflow.edit.stopPicking")
                : t("settings.workflow.edit.pickTarget")}
            </Button>
          </div>
          {picking && (
            <p className="text-ink-2" role="status">
              {t("settings.workflow.edit.picking", {
                rest: circleName(0, drawn, t),
              })}
            </p>
          )}
          {first.on !== "command" && (
            <BoxSteps
              key={first.id}
              exit={first}
              sameEnd={
                first.end === null
                  ? 1
                  : editing.exits.filter((exit) => exit.end === first.end)
                      .length
              }
              parameters={editing.parameters}
              scope={scope}
              os={os}
              onEdit={onEdit}
            />
          )}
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
        </>
      )}
    </section>
  );
};

/** A new exit as far as it is chosen: the values of its form. */
interface NewExit {
  open: boolean;
  from: string;
  on: string;
  keys: string;
  command: string;
  to: string;
  like: string;
  backKeys: string;
  backLike: string;
}

/** A new exit: from a circle, on an event, to a circle or a new one with
 * its way back, doing nothing or what an exit of that circle does. What is
 * chosen and not added stays with the profile it was chosen in. */
const AddExit: React.FC<{
  editing: WorkflowEditing;
  os: OSType;
  /** The circle clicked in the picture: a new value at each click. */
  chosen: Extract<Chosen, { kind: "circle" }> | null;
  circleOptions: (withNew: boolean) => { value: string; label: string }[];
  exitName: (exit: EditableExit) => string;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  several: (edits: WorkflowEdit[]) => WorkflowEdit;
}> = ({ editing, os, chosen, circleOptions, exitName, onEdit, several }) => {
  const { t } = useTranslation();
  const chosenFrom = chosen?.circles ?? null;
  const fresh: NewExit = {
    open: false,
    from: String(chosenFrom?.[0] ?? 0),
    on: "press",
    keys: "",
    command: COMMANDS[0],
    to: "0",
    like: "",
    backKeys: "",
    backLike: "",
  };
  const [form, setForm] = useScopedDraft<NewExit>(
    `${NEW_EXIT_DRAFTS}${chosenFrom?.join(",") ?? ""}`,
    fresh,
  );
  const { from, on, keys, command, to, like, backKeys, backLike } = form;
  const put = (part: Partial<NewExit>) =>
    setForm((now) => ({ ...now, ...part }));
  // A click on a circle in the picture opens the form for it, until it is
  // closed; the next click opens it again.
  const [closed, setClosed] = useState<typeof chosen>(null);
  const open = chosen ? closed !== chosen : form.open;
  const reopen = () => {
    setClosed(null);
    put({ open: true });
  };
  // Cancelled or added, the draft is over: the next exit begins afresh,
  // from the circle clicked then.
  const close = () => {
    setClosed(chosen);
    setForm(fresh);
  };

  const fromCircles =
    chosenFrom && chosenFrom.includes(Number(from))
      ? chosenFrom
      : [Number(from)];
  const doable = editing.exits.filter(
    (exit) =>
      exit.from === Number(from) &&
      Array.isArray(exit.steps) &&
      exit.steps.length > 0,
  );
  const doesOptions = [
    { value: "", label: t("settings.workflow.edit.doesNothing") },
    ...doable.map((exit) => ({ value: exit.id, label: exitName(exit) })),
  ];
  const stepsOf = (exitId: string) =>
    editing.exits.find((exit) => exit.id === exitId)?.steps ?? [];
  const eventKeys = on === "command" ? command : keys;
  const ready =
    (on === "command" || keys !== "") && (to !== NEW || backKeys !== "");

  if (!open)
    return (
      <Button variant="secondary" size="sm" onClick={reopen}>
        {t("settings.workflow.edit.add")}
      </Button>
    );

  const add = async () => {
    const edits: WorkflowEdit[] = fromCircles.map((circle) => ({
      op: "add_exit",
      from: { circle },
      on,
      keys: eventKeys,
      to: targetOf(to),
      steps: like ? stepsOf(like) : [],
      like: like || null,
    }));
    if (to === NEW)
      edits.push({
        op: "add_exit",
        from: { new: 0 },
        on: "press",
        keys: backKeys,
        to: { circle: 0 },
        steps: backLike ? stepsOf(backLike) : [],
        like: backLike || null,
      });
    if (await onEdit(several(edits))) close();
  };

  return (
    <section
      className="space-y-2 rounded border border-line p-3"
      aria-label={t("settings.workflow.edit.add")}
      data-testid="workflow-add"
    >
      <p className="font-semibold">{t("settings.workflow.edit.add")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <span>{t("settings.workflow.edit.from")}</span>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.from")}
          compact
          options={circleOptions(false)}
          selectedValue={from}
          onSelect={(value) => put({ from: value, like: "", backLike: "" })}
        />
        <span>{t("settings.workflow.edit.event")}</span>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.newEvent")}
          compact
          options={["press", "release", "time", "command"].map((value) => ({
            value,
            label: t(`settings.workflow.edit.events.${value}`),
          }))}
          selectedValue={on}
          onSelect={(value) => put({ on: value })}
        />
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {on === "command" ? (
          <>
            <span>{t("settings.workflow.edit.command")}</span>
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
          </>
        ) : (
          <>
            <span>
              {keys
                ? t("settings.workflow.edit.key", {
                    keys: formatKeyCombination(keys, os, t),
                  })
                : t("settings.workflow.edit.noKeyYet")}
            </span>
            <AddKeyButton
              captureId={(now) => `workflow:new:${now}`}
              label={t("settings.workflow.edit.chooseKey")}
              pressKeys={t("settings.workflow.edit.pressKeys")}
              onAdd={(captured) => put({ keys: captured })}
            />
          </>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <span>{t("settings.workflow.edit.target")}</span>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.newTarget")}
          compact
          options={circleOptions(true)}
          selectedValue={to}
          onSelect={(value) => put({ to: value })}
        />
        <span>{t("settings.workflow.edit.does")}</span>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.does")}
          compact
          options={doesOptions}
          selectedValue={like}
          onSelect={(value) => put({ like: value })}
        />
      </div>
      {to === NEW && !backKeys && (
        <p className="text-ink-2" role="status">
          {t("settings.workflow.edit.newCircleWaits")}
        </p>
      )}
      {to === NEW && (
        <div className="flex flex-wrap items-center gap-2">
          <span>
            {backKeys
              ? t("settings.workflow.edit.backKey", {
                  keys: formatKeyCombination(backKeys, os, t),
                })
              : t("settings.workflow.edit.noBackKeyYet")}
          </span>
          <AddKeyButton
            captureId={(now) => `workflow:back:${now}`}
            label={t("settings.workflow.edit.chooseBackKey")}
            pressKeys={t("settings.workflow.edit.pressKeys")}
            onAdd={(captured) => put({ backKeys: captured })}
          />
          <span>{t("settings.workflow.edit.backDoes")}</span>
          <Dropdown
            ariaLabel={t("settings.workflow.edit.backDoes")}
            compact
            options={doesOptions}
            selectedValue={backLike}
            onSelect={(value) => put({ backLike: value })}
          />
        </div>
      )}
      <div className="flex gap-2">
        <Button size="sm" disabled={!ready} onClick={() => void add()}>
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={close}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </div>
    </section>
  );
};
