import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useOsType } from "@/hooks/useOsType";
import { jumpWaits } from "@/lib/settingJump";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import {
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { WorkflowPicture } from "./WorkflowPicture";
import { PostProcessWhen } from "../PostProcessMode";
import { WorkflowList } from "./WorkflowList";
import { useDarkTheme } from "./useDarkTheme";
import { useSettingsStore } from "@/stores/settingsStore";
import { WorkflowDefaults, useRowText } from "./WorkflowDefaults";
import {
  DEFAULTS_ROWS,
  type DefaultsRow,
  type DefaultsTab,
} from "./defaultsTable";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import { BoxField, type FieldProps, type Opened } from "./BoxField";
import { boxOf, circleOf, type Chosen } from "./followPicture";
import { CircleField } from "./CircleField";
import { commandsOf, CommandRows } from "./CommandRows";
import { OneOf } from "./OneOf";
import { drawsWhatIsEdited, restOf } from "./sameWorkflow";
import { usePreviousWorkflow } from "./PreviousState";
import { useDrawnWorkflow } from "./useDrawnWorkflow";
import { useWorkflowChanges } from "./useWorkflowChanges";
import { WorkflowBar, type Panel } from "./WorkflowBar";
import { WorkflowField } from "./WorkflowField";
import { WorkflowPanel } from "./WorkflowPanel";
import { Said, WorkflowMessages } from "./WorkflowMessages";
import { hintSentence, leftOutSentence, ruleLine } from "./workflowSentences";
import { StartingPoints } from "./StartingPoints";

const CLOSED: Opened = { steps: [], more: false, commands: [] };

/**
 * DanyWhere: the page "Workflow", for the defaults and each profile: what
 * the layer's keys do, as the diagram the user approved, made by the
 * program from the settings as they are (`get_workflow_view`). A click on
 * a box or a circle, or a row of the list, opens the field at it, in which
 * it is changed; what holds for the whole workflow opens with the buttons
 * above the diagram (`WorkflowBar`), and below it stand only two closed
 * rows, the commands from outside and the diagram as a list.
 * Every valid change is stored at once (`edit_workflow`), undo lives as long
 * as the page, and the starting picture is the defaults' in a profile, the
 * factory's in the defaults. The state before the last change comes back
 * after a restart too (`PreviousState.tsx`).
 */
export const WorkflowSettings: React.FC = () => {
  const { t } = useTranslation();
  const os = useOsType();
  const dark = useDarkTheme();
  const { scope, settings } = useAskedScope();
  const scopeKey = JSON.stringify(scope);
  const [picking, setPicking] = useState(false);
  const [capturing, setCapturing] = useState(false);
  const [opened, setOpened] = useState<Opened>(CLOSED);
  /** Whether the field was opened by keyboard, from the list, and how often
   * one was opened: each opening is a field of its own. */
  const [byList, setByList] = useState(false);
  const [openings, setOpenings] = useState(0);
  /** Whether it was opened by a click on its box or circle, which then stays
   * under the pointer. */
  const [clicked, setClicked] = useState(false);
  /** What a button above the diagram opened. */
  const [panel, setPanel] = useState<Panel | null>(null);
  /** The tab the defaults open at, where a jump asked for one. */
  const [atTab, setAtTab] = useState<DefaultsTab | undefined>(undefined);
  const opener = useRef<HTMLElement | null>(null);
  const target = useRef<((circle: number) => void) | null>(null);
  useEffect(() => {
    setPicking(false);
    setOpened(CLOSED);
    setPanel(null);
  }, [scopeKey]);

  // A jump from the page "Profile" to a value that stands behind a button
  // above the diagram opens what holds it. When a dictation is
  // post-processed takes the jump there and lights up (`ScopedSetting`); the
  // defaults have no such row and open at the value's tab.
  const jump = useSettingJump((state) => state.jump);
  useEffect(() => {
    const of: Scope = JSON.parse(scopeKey);
    if (!jump || !jumpWaits(jump, Date.now())) return;
    if (of.kind !== "profile" || jump.profileId !== of.id) return;
    if (jump.field === "post_process_mode") {
      setPanel("postProcess");
      return;
    }
    const row = DEFAULTS_ROWS.find(
      ({ field, workflow }) => field === jump.field && !workflow,
    );
    if (!row) return;
    const { claim } = useSettingJump.getState();
    if (!claim(of.id, [jump.field], jump.entry)) return;
    setAtTab(row.tab);
    setPanel("defaults");
  }, [jump, scopeKey]);

  // A step's own values in the picture, named as the field of the
  // defaults names them (W11).
  const labels = useValueLabels();
  const rowText = useRowText();
  const storedSettings = useSettingsStore((state) => state.settings);
  const valueWords = useMemo<ValueWords>(() => {
    const values =
      (storedSettings &&
        scopeValues(
          storedSettings as unknown as LayeredSettings,
          JSON.parse(scopeKey),
        )) ??
      {};
    const rowOf = (field: string): DefaultsRow =>
      DEFAULTS_ROWS.find((row) => row.field === field && !row.workflow) ?? {
        field,
        tab: "recording",
        kind: "page",
      };
    return {
      name: (field) => {
        const row = rowOf(field);
        return row.ownLabel
          ? t(`settings.workflow.defaults.labels.${row.ownLabel}`)
          : labels.fieldLabel(field);
      },
      value: (field, json) => {
        try {
          return rowText(rowOf(field), JSON.parse(json), values);
        } catch {
          return json;
        }
      },
    };
  }, [storedSettings, scopeKey, labels, rowText, t]);

  const {
    read,
    viewFailed,
    shown,
    failed,
    drawing,
    chosen,
    setChosen,
    changed,
    behind,
    begin,
    refuse,
    added,
    unmark,
    readAgain,
  } = useDrawnWorkflow(scope, settings, os, dark, valueWords);
  const view = read?.scopeKey === scopeKey ? read.view : undefined;
  const editing = read?.scopeKey === scopeKey ? read.editing : null;
  const drawn = shown?.drawn ?? null;

  /** Closes the field; the focus goes back to the list's button it was
   * opened with. */
  const close = useCallback(() => {
    setChosen(null);
    setPicking(false);
    setOpened(CLOSED);
    const from = opener.current;
    opener.current = null;
    if (from) from.focus();
  }, [setChosen]);
  const {
    message,
    quiet,
    onPanelEdit,
    onCommandEdit,
    onFieldEdit,
    undo,
    undoable,
    applyTemplate,
    restorePrevious,
    startOver,
  } = useWorkflowChanges({
    scopeKey,
    os,
    picture: { behind, begin, refuse, unmark, readAgain },
    close,
  });
  const open = (next: Chosen, from: HTMLElement | null) => {
    opener.current = from;
    setByList(from !== null);
    setClicked(from === null);
    setOpenings((n) => n + 1);
    setPicking(false);
    setOpened(CLOSED);
    quiet();
    setChosen(next);
  };
  const previous = usePreviousWorkflow(scope, read);
  const isDefaults = scope.kind === "defaults";
  // What the buttons above the diagram have to open: a workflow this build
  // can't change has no template, only the state before.
  const canStart = !!editing && (editing.editable || previous !== null);
  const panels: Panel[] = [
    ...(view && canStart ? (["template"] as const) : []),
    ...(view ? (["defaults"] as const) : []),
    "postProcess",
  ];
  const openPanel = panel && panels.includes(panel) ? panel : null;

  // Boxes and circles name the exits of the workflow drawn: where that is
  // another one than the page changes, only rest is the same in both.
  const inPicture = shown?.scopeKey === scopeKey ? shown : null;
  const clickable = !!drawn && !!inPicture?.editing?.editable;
  const whole = useMemo(
    () =>
      inPicture?.view?.keys_unheard !== "no_library" ||
      !inPicture.editing ||
      drawsWhatIsEdited(inPicture.view, inPicture.editing),
    [inPicture],
  );
  const known = drawn && !whole ? restOf(drawn) : drawn;
  const onPick = (picked: Chosen | null) => {
    if (!drawn || !clickable) return;
    if (picking) {
      const circle = circleOf(known, picked);
      if (circle) target.current?.(circle.circles[0]);
      return;
    }
    if (picked) open(picked, null);
    else close();
  };

  const box = clickable ? boxOf(known, chosen) : undefined;
  const circle = clickable ? circleOf(known, chosen) : undefined;
  const openAt = box || circle ? chosen : null;
  const fieldProps = (): FieldProps => ({
    editing: inPicture!.editing!,
    drawn: known!,
    scope,
    os,
    onEdit: onFieldEdit,
    picking,
    onPicking: (on) => {
      // What was said of the change before is no word on the target.
      if (on) quiet();
      setPicking(on);
    },
    onTarget: (take) => {
      target.current = take;
    },
    onCapturing: setCapturing,
    onClose: close,
  });
  const circleIn = (number: number) =>
    t("settings.workflow.list.circleNumber", { n: number });
  const field = (box || circle) && (
    <WorkflowField
      key={openings}
      title={
        box
          ? t("settings.workflow.edit.boxIn", {
              event: box.event,
              circle: circleIn(box.from),
            })
          : whole
            ? t("settings.workflow.edit.addFrom", {
                circle: circleIn(circle!.number),
              })
            : circleIn(circle!.number)
      }
      onClose={close}
      line={
        picking
          ? {
              text: t("settings.workflow.edit.picking"),
              onStop: () => setPicking(false),
            }
          : null
      }
      // What lies over the page has Escape first.
      capturing={capturing || openPanel !== null}
      takesFocus={byList}
      message={message?.inCommands || openPanel ? null : message}
      busy={drawing ? t("settings.workflow.drawing.busy") : null}
    >
      {inPicture!.view!.keys_unheard && (
        <p className="text-ink-2" data-testid="workflow-unheard">
          {t(`settings.workflow.unheard.${inPicture!.view!.keys_unheard}`)}
        </p>
      )}
      {box ? (
        <BoxField
          {...fieldProps()}
          box={box}
          notes={inPicture!
            .view!.hints.filter((hint) => box.exits.includes(hint.exit ?? ""))
            .map((hint) => hintSentence(hint, os, t))}
          prompts={inPicture!.view!.prompts}
          valueWords={valueWords}
          opened={opened}
          onOpened={setOpened}
        />
      ) : (
        <CircleField
          {...fieldProps()}
          circle={circle!}
          asksPicture={!byList}
          takesKeys={whole}
          commandsOpen={opened.commands}
          onCommandsOpen={(commands) => setOpened({ ...opened, commands })}
          onAdded={(exit) => {
            setClicked(false);
            added(exit);
          }}
        />
      )}
    </WorkflowField>
  );

  const states: { text: string; wrong: boolean }[] = [];
  if (editing && !editing.editable)
    states.push({
      text: t("settings.workflow.edit.notEditable"),
      wrong: false,
    });
  else if (editing?.changed && !editing.runs)
    states.push({ text: t("settings.workflow.edit.notRunning"), wrong: true });
  if (view?.keys_unheard)
    states.push({
      text: t(`settings.workflow.unheard.${view.keys_unheard}`),
      wrong: false,
    });
  const notes = view
    ? [
        // Where a box has a field, it says so there.
        ...(!clickable &&
        !view.keys_unheard &&
        view.unreached_transitions.length > 0
          ? [t("settings.workflow.grey")]
          : []),
        ...view.left_out.map((entry) => leftOutSentence(entry, os, t)),
        ...view.hints.map((hint) => hintSentence(hint, os, t)),
      ]
    : [];

  // An answer is said once: over the page while something is open there,
  // else in the row of the commands, the field, or above the diagram.
  const above = !openPanel && !field && !message?.inCommands ? message : null;
  return (
    <div className="w-full space-y-6">
      <SettingsGroup
        title={t("settings.workflow.title")}
        description={t("settings.workflow.description")}
        titleAction={
          // DanyWhere: the manual's chapter on the page Workflow.
          <ManualHelpButton
            page={MANUAL_PAGES.workflow}
            chapter={t("manual.chapters.workflow")}
          />
        }
      >
        <div className="px-4 py-3 space-y-3">
          {view === null && (
            <p className="text-sm text-ink-2">{t("settings.workflow.none")}</p>
          )}
          {view && !isDefaults && (
            <div data-testid="workflow-follows">
              <OneOf
                shown={view.follows_defaults ? 0 : 1}
                className="text-sm text-ink-2"
              >
                <p>{t("settings.workflow.follows")}</p>
                <p>{t("settings.workflow.ownWorkflow")}</p>
              </OneOf>
            </div>
          )}
          {viewFailed && (
            <p className="text-sm text-error">
              {t("settings.workflow.viewFailed")}
            </p>
          )}
          {failed && (
            <p className="text-sm text-error">
              {t("settings.workflow.failed")}
            </p>
          )}
          {view && !drawn && !failed && (
            <p className="text-sm text-ink-3">
              {t("settings.workflow.drawing.busy")}
            </p>
          )}
          <WorkflowBar
            os={os}
            undoable={editing?.editable ? undoable : null}
            onUndo={() => void undo()}
            panels={panels}
            onOpen={(next) => {
              quiet();
              setAtTab(undefined);
              setPanel(next);
            }}
          />
          {view && (
            <WorkflowMessages
              states={states}
              notes={notes}
              clickable={!clickable || !drawn ? "none" : whole ? "all" : "rest"}
              message={above}
              drawing={!!drawn && !field && drawing}
            />
          )}
          {/* Without a picture no circle opens a field, so the commands, which
              may be the only way to dictate, stand in its place. */}
          {view && failed && !drawn && editing?.editable && (
            <div className="space-y-2 text-sm" data-testid="workflow-commands">
              <p className="font-semibold">
                {t("settings.workflow.edit.commandsCount", {
                  n: String(commandsOf(editing).length),
                })}
              </p>
              <p className="text-ink-2">
                {t("settings.workflow.edit.commandsWhy")}
              </p>
              <CommandRows
                editing={editing}
                drawn={null}
                onEdit={onCommandEdit}
                exits={commandsOf(editing)}
                named
              />
              {!openPanel && message?.inCommands && (
                <Said message={message} drawing={drawing} />
              )}
            </div>
          )}
          {view && drawn && (
            <WorkflowPicture
              drawn={drawn}
              of={shown!.scopeKey}
              moved={shown!.moved}
              label={t("settings.workflow.picture.label")}
              takes={
                !clickable
                  ? "none"
                  : !whole
                    ? "rest"
                    : picking
                      ? "circles"
                      : "all"
              }
              onPick={onPick}
              chosen={openAt}
              changed={changed}
              field={field}
              opened={`${openings} ${opened.steps.join(",")} ${opened.more} ${opened.commands.join(",")}`}
              narrow={picking}
              bring={!clicked}
            />
          )}
          {drawn && (
            <WorkflowList
              drawn={drawn}
              onChoose={clickable ? open : undefined}
              restOnly={!whole}
            />
          )}
        </div>
      </SettingsGroup>
      {openPanel && (
        <WorkflowPanel
          key={openPanel}
          title={
            openPanel === "template"
              ? t("settings.workflow.templates.heading")
              : openPanel === "defaults"
                ? t("settings.workflow.defaults.title")
                : t("settings.postProcessing.mode.title")
          }
          large={openPanel === "defaults" && !!editing?.editable}
          onClose={() => setPanel(null)}
          message={message}
          drawing={drawing}
        >
          {openPanel === "template" && editing && (
            <StartingPoints
              scope={scope}
              os={os}
              editing={editing}
              follows={!!view?.follows_defaults}
              previous={previous}
              onTemplate={applyTemplate}
              onStartOver={startOver}
              onPrevious={restorePrevious}
              onDone={() => setPanel(null)}
            />
          )}
          {openPanel === "defaults" &&
            view &&
            (editing?.editable ? (
              <WorkflowDefaults
                scope={scope}
                editing={editing}
                os={os}
                startsAt={atTab}
                onEdit={onPanelEdit}
              />
            ) : (
              // One this build can't change shows only what it says itself.
              <div className="text-sm text-ink-2" data-testid="workflow-pieces">
                <p>{t("settings.workflow.pieces.heading")}</p>
                <ul className="list-disc ps-5">
                  <li>{ruleLine(t, "text", view.pieces.text)}</li>
                  <li>{ruleLine(t, "context", view.pieces.context)}</li>
                </ul>
              </div>
            ))}
          {/* When a dictation is post-processed (on request, always, never):
              the workflow's ends read it as the lists do, and the page Post
              Process no longer has it. */}
          {openPanel === "postProcess" && <PostProcessWhen />}
        </WorkflowPanel>
      )}
    </div>
  );
};
