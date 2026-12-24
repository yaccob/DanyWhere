import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type JsonValue,
  type PlannedChange,
  type PreviousWorkflow,
  type Result,
  type Template,
  type PieceRuleView,
  type WorkflowHint,
  type WorkflowLeftOut,
} from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { saving } from "@/lib/fieldSaves";
import { inTurn } from "@/lib/inTurn";
import { keyCaptureRuns } from "@/lib/keyCapture";
import { MANUAL_PAGES } from "@/lib/manual";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { T, ValueWords } from "@/lib/workflowDiagram/fromView";
import {
  placeOfScope,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { undoKeys, wantsUndo } from "@/lib/windowKeys";
import { WorkflowPicture } from "./WorkflowPicture";
import { PostProcessWhen } from "../PostProcessMode";
import { WorkflowList } from "./WorkflowList";
import { useDarkTheme } from "./useDarkTheme";
import { APP_BINDINGS, PIECE_BINDINGS } from "@/lib/appKeys";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  askBeforeReplacing,
  useWorkflowGuard,
} from "@/stores/workflowGuardStore";
import { forgetDrafts } from "@/stores/scopedDraftStore";
import { useSelectionOnRequest } from "@/hooks/useSelectionOnRequest";
import { Button } from "../../ui/Button";
import { WorkflowDefaults, useRowText } from "./WorkflowDefaults";
import { DEFAULTS_ROWS, type DefaultsRow } from "./defaultsTable";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import { BoxField, type FieldProps, type Opened } from "./BoxField";
import { boxOf, circleOf, type Chosen, type Renamed } from "./followPicture";
import { NewExitField } from "./NewExitField";
import { OneOf } from "./OneOf";
import {
  blockedSentence,
  usePreviousState,
  usePreviousWorkflow,
} from "./PreviousState";
import { useDrawnWorkflow } from "./useDrawnWorkflow";
import { WorkflowEditor } from "./WorkflowEditor";
import { WorkflowField } from "./WorkflowField";
import { WorkflowTemplates } from "./WorkflowTemplates";
import {
  commandAsTyped,
  NEW_EXIT_DRAFTS,
  refusalSentence,
  toldSentence,
  type WorkflowEdit,
} from "./workflowEdits";

/** One entry of the page's undo: a change of the workflow handed back by
 * `edit_workflow`, or what brings back whole workflows with their lists and
 * mode (`undo_workflow_template`): a template's, a change's that replaced a
 * changed one, or the one a state brought back took the place of. */
type Undo =
  | { edit: JsonValue; renamed: Renamed | null }
  | { replaced: JsonValue };

/** The key that starts a spoken instruction from rest in every template
 * (`danywhere_core::workflow::templates::INSTRUCTION_FROM_REST`). */
const INSTRUCTION_FROM_REST = "ctrl+shift+i";

const keysOf = (keys: string, os: OSType, t: T) =>
  formatKeyCombination(keys, os, t);

/** One rule of the pieces as the page says it. */
const ruleLine = (
  t: T,
  kind: "text" | "context",
  rule: PieceRuleView,
): string =>
  t(`settings.workflow.pieces.${kind}`, {
    along: t(
      rule.along
        ? "settings.workflow.pieces.yes"
        : "settings.workflow.pieces.no",
    ),
    after: t(`settings.workflow.pieces.after.${rule.after}`, {
      defaultValue: rule.after,
    }),
  });

/** An entry of the lists left out, in a sentence. */
export const leftOutSentence = (
  entry: WorkflowLeftOut,
  os: OSType,
  t: T,
): string => {
  const list = (name: string) =>
    t(`settings.workflow.leftOut.lists.${name}`, { defaultValue: name });
  switch (entry.kind) {
    case "twice":
      return t("settings.workflow.leftOut.twice", {
        list: list(entry.list),
        keys: keysOf(entry.keys, os, t),
      });
    case "unreadable":
      return t("settings.workflow.leftOut.unreadable", {
        list: list(entry.list),
        keys: entry.keys,
      });
    case "overlap":
      return t("settings.workflow.leftOut.overlap", {
        first: keysOf(entry.first, os, t),
        keys: keysOf(entry.keys, os, t),
      });
    case "other":
      return t("settings.workflow.leftOut.other", { reason: entry.reason });
  }
};

/** A hint of the checks, in a sentence: a command's names the command as it
 * is typed, since the diagram doesn't draw it. */
export const hintSentence = (hint: WorkflowHint, os: OSType, t: T): string =>
  t(`settings.workflow.hints.${hint.code}`, {
    keys: hint.keys
      ? keysOf(hint.keys, os, t)
      : hint.command
        ? commandAsTyped(hint.command)
        : "",
    defaultValue: t("settings.workflow.hints.other", { code: hint.code }),
  });

const CLOSED: Opened = { steps: [], more: false };

/** Where the page's changes wait for each other (`inTurn`). */
const TURN = "workflow-page";

/** How long a press lasts at most from where it takes the cursor out of a
 * field to its click, in milliseconds. */
const ONE_PRESS = 1000;

/** Asks before `change`, one of the workflow of `scope`, where it replaces
 * another layer's changed one: only the defaults' reaches others, the
 * profiles that follow their keys. `null`: not to be made. */
const askBeside = async (scope: Scope, change: PlannedChange) =>
  scope.kind === "defaults"
    ? askBeforeReplacing([change])
    : { layers: [], undo: [] };

/** Whether `change` is made in the layer named by `scopeKey`. */
const isMadeIn = (change: PlannedChange, scopeKey: string): boolean => {
  const scope: Scope = JSON.parse(scopeKey);
  if ("scope" in change)
    return placeOfScope(change.scope) === placeOfScope(scope);
  if ("id" in change) return scope.kind === "profile" && scope.id === change.id;
  return scope.kind === "defaults";
};

/** The key an edit gives another name. */
const renamedBy = (edit: WorkflowEdit): Renamed | null =>
  edit.op === "rename_key" ? { from: edit.from, to: edit.to } : null;

/**
 * DanyWhere: the page "Workflow", for the defaults and each profile: what
 * the layer's keys do, as the diagram the user approved, made by the
 * program from the settings as they are (`get_workflow_view`). A click on
 * a box or a circle, or a row of the list, opens the field at it, in which
 * it is changed; what holds for the whole workflow stands below the diagram.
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
  const opener = useRef<HTMLElement | null>(null);
  const target = useRef<((circle: number) => void) | null>(null);
  /** What came of the last change; `below` where it was made below the
   * diagram, and is answered there. */
  const [message, setMessage] = useState<{
    text: string;
    refused: boolean;
    below?: boolean;
  } | null>(null);
  const [asking, setAsking] = useState(false);
  // Undo for the page's session, per layer: each entry the change that
  // undoes one (`Done.undo`), or what takes a template back, newest last.
  const [undos, showUndos] = useState<Undo[]>([]);
  // As they are now, for an undo that waited for the change before it.
  const undosNow = useRef<Undo[]>([]);
  const setUndos = useCallback((next: (before: Undo[]) => Undo[]) => {
    undosNow.current = next(undosNow.current);
    showUndos(undosNow.current);
  }, []);
  // How many changes are under way or wait for their turn.
  const underWay = useRef(0);
  /** A change came while the one before it was still being made, and wasn't:
   * the page says so, also beside what comes of the one before. */
  const tooSoon = useRef<{ below: boolean; at: number } | null>(null);
  /** The person goes on: a change turned down before is no longer said. One
   * that this very press turned down, a text left by it, still is; true
   * then. */
  const stillSaid = useCallback((): boolean => {
    if (tooSoon.current && Date.now() - tooSoon.current.at < ONE_PRESS)
      return true;
    tooSoon.current = null;
    return false;
  }, []);
  /** Makes `change` once those before it are over; a Quit waits for it from
   * now on, not only once it is the program's. */
  const inLine = useCallback(
    <R,>(change: () => Promise<R>): Promise<R> => {
      stillSaid();
      underWay.current += 1;
      return saving(
        inTurn(TURN, change).finally(() => {
          underWay.current -= 1;
        }),
      );
    },
    [stillSaid],
  );
  // The layer the page shows now: what an answer that comes later brings
  // for the one before (its undo, its sentence) is nothing for this one.
  const layer = useRef(scopeKey);
  useEffect(() => {
    layer.current = scopeKey;
    tooSoon.current = null;
    setUndos(() => []);
    setPicking(false);
    setOpened(CLOSED);
    setMessage(null);
    setAsking(false);
  }, [scopeKey, setUndos]);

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
  /** The box or circle whose button in the list has the focus. */
  const [focused, setFocused] = useState<Chosen | null>(null);

  // The shortcuts of the whole app (`danywhere_core::app_keys`) do the same
  // in every circle and end nothing: they stand beside the picture, never
  // in it, each with its keys and name as Application settings name it.
  const bindings = useSettingsStore((state) => state.settings?.bindings);
  const readsSelection = useSelectionOnRequest() !== false;
  const appKeys = APP_BINDINGS.flatMap((id) => {
    const keys = bindings?.[id]?.current_binding?.trim();
    if (!keys) return [];
    const name = t(`settings.general.shortcut.bindings.${id}.name`);
    const line = `${keysOf(keys, os, t)}: ${name}`;
    return [
      !readsSelection && PIECE_BINDINGS.includes(id)
        ? `${line} (${t("settings.general.shortcut.notOnThisSystem")})`
        : line,
    ];
  });

  /** Says what came of a change. */
  const say = useCallback(
    (text: string, refused: boolean, below = false) => {
      const second = tooSoon.current;
      setMessage(
        second
          ? {
              text: `${text} ${t("settings.workflow.edit.tooSoon")}`,
              refused: true,
              below: second.below,
            }
          : { text, refused, below },
      );
    },
    [t],
  );

  /** Hands `edit` to the core, in its turn (`inLine`); true where it went
   * in. */
  const run = useCallback(
    async (
      edit: JsonValue,
      renamed: Renamed | null,
      from: "field" | "page" | "undo",
    ): Promise<boolean> => {
      const below = from === "page";
      try {
        const of: Scope = JSON.parse(scopeKey);
        const beside = await askBeside(of, {
          kind: "edit_workflow",
          scope: of,
          edit,
        });
        if (beside === null) return false;
        begin(renamed);
        const answer = await commands.editWorkflow(JSON.parse(scopeKey), edit);
        if (answer.status === "error") {
          refuse();
          say(refusalSentence(answer.error, t), true, below);
          return false;
        }
        readAgain();
        if (layer.current !== scopeKey) return true;
        const { told, undo } = answer.data;
        if (from !== "undo" && undo != null)
          setUndos((before) => [
            ...before,
            beside.layers.length > 0
              ? { replaced: beside.undo }
              : {
                  edit: undo,
                  renamed: renamed && { from: renamed.to, to: renamed.from },
                },
          ]);
        say(
          from === "undo"
            ? t("settings.workflow.edit.told.undone")
            : toldSentence(told, t),
          false,
          below,
        );
        return true;
      } catch {
        refuse();
        say(t("settings.workflow.edit.failed"), true, below);
        return false;
      }
    },
    [scopeKey, t, say, setUndos, begin, refuse, readAgain],
  );
  /** Makes a change of the page. An edit names what stood on the page as a
   * whole (`useDrawnWorkflow`, `behind`): one made before the page shows
   * what the change before it left would take that one back, so it isn't
   * made, and the page says so. */
  const editFrom = useCallback(
    (from: "field" | "page") => async (edit: WorkflowEdit) => {
      const below = from === "page";
      if (underWay.current > 0 || behind(from === "field")) {
        tooSoon.current = { below, at: Date.now() };
        setMessage({
          text: t("settings.workflow.edit.tooSoon"),
          refused: true,
          below,
        });
        return false;
      }
      tooSoon.current = null;
      return inLine(() =>
        run(edit as unknown as JsonValue, renamedBy(edit), from),
      );
    },
    [run, inLine, behind, t],
  );
  const onEdit = useMemo(() => editFrom("page"), [editFrom]);
  const onFieldEdit = useMemo(() => editFrom("field"), [editFrom]);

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
  const open = (next: Chosen, from: HTMLElement | null) => {
    opener.current = from;
    setByList(from !== null);
    setClicked(from === null);
    setOpenings((n) => n + 1);
    setPicking(false);
    setOpened(CLOSED);
    if (!stillSaid()) setMessage(null);
    setChosen(next);
  };

  /** Takes the last change back, one still under way too: what it takes
   * back is a whole workflow, so it needs nothing the page shows. */
  const undo = () =>
    inLine(async () => {
      const last = undosNow.current[undosNow.current.length - 1];
      if (last === undefined) return;
      const done =
        "replaced" in last
          ? await bringBack(last.replaced)
          : await run(last.edit, last.renamed, "undo");
      if (done) setUndos((before) => before.filter((one) => one !== last));
    });
  // A change beside the diagram, when a dictation is post-processed, that
  // replaced this layer's changed workflow after the question: undo brings
  // the workflow back with the choice before.
  const latestReplaced = useRef(() => {});
  latestReplaced.current = () => {
    close();
    setMessage(null);
    replaced();
  };
  useEffect(
    () =>
      useWorkflowGuard.subscribe((now, before) => {
        if (now.replaced === null || now.replaced === before.replaced) return;
        const { planned, undo } = now.replaced;
        if (!planned.some((change) => isMadeIn(change, layer.current))) return;
        setUndos((entries) => [...entries, { replaced: undo }]);
        latestReplaced.current();
      }),
    [setUndos],
  );
  // ⌘Z or Ctrl+Z anywhere on the page, but not where one types.
  const latestUndo = useRef(undo);
  latestUndo.current = undo;
  const undoable = undos.length > 0;
  useEffect(() => {
    if (!undoable) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || keyCaptureRuns()) return;
      if (!wantsUndo(event, os)) return;
      event.preventDefault();
      if (!event.repeat) void latestUndo.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [undoable, os]);

  /** Another workflow took the place of the layer's: an exit begun in the
   * one before names its circles and exits, which may be others now. */
  const replaced = () => {
    forgetDrafts(JSON.parse(scopeKey), "workflow", NEW_EXIT_DRAFTS);
    unmark();
    readAgain();
  };
  /** Puts another whole workflow in the layer's place by `make`, which
   * gives back what takes it back, once the page asked: a template's, or
   * the state before. What `make` was refused with, or that it failed
   * (`null`), says `why`. */
  const replaceWhole = async (
    change: PlannedChange,
    make: () => Promise<Result<JsonValue, string>>,
    done: string,
    why: (code: string | null) => string,
  ) => {
    const refused = (code: string | null) => say(why(code), true, true);
    try {
      const beside = await askBeside(JSON.parse(scopeKey), change);
      if (beside === null) return;
      const answer = await make();
      if (answer.status === "error") {
        refused(answer.error);
        // What the page showed may be another by now.
        readAgain();
        return;
      }
      replaced();
      if (layer.current !== scopeKey) return;
      const undone = beside.layers.length > 0 ? beside.undo : answer.data;
      setUndos((before) => [...before, { replaced: undone }]);
      close();
      say(done, false, true);
    } catch {
      refused(null);
    }
  };
  /** Makes the layer's workflow from `template`. */
  const applyTemplate = (template: Template) => {
    const of: Scope = JSON.parse(scopeKey);
    return replaceWhole(
      { kind: "apply_template", scope: of, template },
      () => commands.applyWorkflowTemplate(of, template),
      t("settings.workflow.edit.told.templateApplied", {
        keys: keysOf(INSTRUCTION_FROM_REST, os, t),
      }),
      () => t("settings.workflow.templates.failed"),
    );
  };
  /** Brings back the state before the last change. */
  const restorePrevious = ({ id }: PreviousWorkflow) => {
    const of: Scope = JSON.parse(scopeKey);
    return replaceWhole(
      { kind: "restore_previous", scope: of, state: id },
      () => commands.restorePreviousWorkflow(of, id),
      t("settings.workflow.edit.told.broughtBack"),
      (code) =>
        code === null
          ? t("settings.workflow.edit.failed")
          : code === "previous-gone"
            ? t("settings.workflow.refused.gone")
            : blockedSentence(code, os, t),
    );
  };
  const before = usePreviousState(
    scope,
    os,
    usePreviousWorkflow(scope, read),
    (previous) => void inLine(() => restorePrevious(previous)),
  );
  /** Brings back what a template, a state brought back or another change
   * replaced; true where it went. */
  const bringBack = async (undone: JsonValue): Promise<boolean> => {
    try {
      const answer = await commands.undoWorkflowTemplate(undone);
      if (answer.status === "error") {
        say(t("settings.workflow.edit.failed"), true);
        return false;
      }
      close();
      say(t("settings.workflow.edit.told.undone"), false);
      replaced();
      return true;
    } catch {
      say(t("settings.workflow.edit.failed"), true);
      return false;
    }
  };
  const startOver = async () => {
    const of: Scope = JSON.parse(scopeKey);
    if (!(await askBeside(of, { kind: "start_over", scope: of }))) return;
    try {
      const answer = await commands.startWorkflowOver(of);
      if (answer.status === "error") {
        say(refusalSentence(answer.error, t), true, true);
        return;
      }
      setUndos(() => []);
      close();
      say(t("settings.workflow.edit.told.startedOver"), false, true);
      replaced();
    } catch {
      say(t("settings.workflow.edit.failed"), true, true);
    }
  };
  const isDefaults = JSON.parse(scopeKey).kind === "defaults";
  // In a profile the starting picture takes its own entries and its own
  // workflow away (undo can't bring them back, the previous state does), so
  // the page asks unless the profile follows the defaults with nothing of
  // its own.
  const ownEntries = editing?.own_entries ?? 0;
  const asksFirst = isDefaults || ownEntries > 0 || !view?.follows_defaults;
  const back = { previous: t("settings.workflow.previous.button") };
  const askText = isDefaults
    ? t("settings.workflow.edit.startOverAsk", back)
    : ownEntries > 0
      ? t("settings.workflow.edit.startOverProfileAsk", {
          n: String(ownEntries),
          ...back,
        })
      : t("settings.workflow.edit.startOverProfileWorkflowAsk", back);

  // Boxes and circles name the exits of the workflow drawn: only where it
  // is the one the keys run with (not where no key is heard here).
  const inPicture = shown?.scopeKey === scopeKey ? shown : null;
  const clickable =
    !!inPicture?.editing?.editable && !inPicture.view?.keys_unheard;
  const onPick = (picked: Chosen | null) => {
    if (!drawn || !clickable) return;
    if (picking) {
      const circle = circleOf(drawn, picked);
      if (circle) target.current?.(circle.circles[0]);
      return;
    }
    if (picked) open(picked, null);
    else close();
  };

  const box = clickable ? boxOf(drawn, chosen) : undefined;
  const circle = clickable ? circleOf(drawn, chosen) : undefined;
  const openAt = box || circle ? chosen : null;
  const fieldProps = (): FieldProps => ({
    editing: inPicture!.editing!,
    drawn: drawn!,
    scope,
    os,
    onEdit: onFieldEdit,
    picking,
    onPicking: (on) => {
      // What was said of the change before is no word on the target.
      if (on && !stillSaid()) setMessage(null);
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
          : t("settings.workflow.edit.addFrom", {
              circle: circleIn(circle!.number),
            })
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
      capturing={capturing}
      takesFocus={byList}
      message={message?.below ? null : message}
      busy={drawing ? t("settings.workflow.drawing.busy") : null}
    >
      {box ? (
        <BoxField
          {...fieldProps()}
          box={box}
          prompts={inPicture!.view!.prompts}
          valueWords={valueWords}
          opened={opened}
          onOpened={setOpened}
        />
      ) : (
        <NewExitField
          {...fieldProps()}
          circle={circle!}
          asksPicture={!byList}
          onAdded={(exit) => {
            setClicked(false);
            added(exit);
          }}
        />
      )}
    </WorkflowField>
  );

  const notes: string[] = [];
  if (view) {
    if (view.keys_unheard)
      notes.push(t(`settings.workflow.unheard.${view.keys_unheard}`));
    else if (view.unreached_transitions.length)
      notes.push(t("settings.workflow.grey"));
    for (const entry of view.left_out)
      notes.push(leftOutSentence(entry, os, t));
    for (const hint of view.hints) notes.push(hintSentence(hint, os, t));
  }

  const saying = [message?.text, drawing && t("settings.workflow.drawing.busy")]
    .filter(Boolean)
    .join(" ");
  /** What came of the last change, where it was made; above the diagram
   * `onOneLine`, since a second one would move the diagram. */
  const said = (onOneLine: boolean) => (
    <p
      role="status"
      data-testid="workflow-message"
      title={onOneLine ? saying : undefined}
      className={`text-sm ${onOneLine ? "truncate " : ""}${
        message?.refused ? "text-error" : "text-ink-2"
      }`}
    >
      {saying}
    </p>
  );
  const saysAbove =
    !field && !!drawn && !message?.below && !!(message || drawing);
  const saysBelow = !!message && (!!message.below || !drawn);
  const undoName = t("settings.workflow.edit.undo");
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
          {view && drawn && (
            <WorkflowPicture
              drawn={drawn}
              of={shown!.scopeKey}
              moved={shown!.moved}
              label={t("settings.workflow.picture.label")}
              takes={!clickable ? "none" : picking ? "circles" : "all"}
              onPick={onPick}
              chosen={openAt}
              changed={changed}
              focused={focused}
              field={field}
              opened={`${openings} ${opened.steps.join(",")} ${opened.more}`}
              narrow={picking}
              bring={!clicked}
              before={
                editing?.editable && (
                  <Button
                    variant="secondary"
                    size="sm"
                    className="shrink-0 whitespace-nowrap"
                    disabled={!undoable}
                    title={`${undoName} (${undoKeys(os, t)})`}
                    onClick={() => void undo()}
                  >
                    {undoName}
                  </Button>
                )
              }
            >
              {(clickable || saysAbove) && (
                <OneOf shown={saysAbove ? 1 : 0} className="px-1 text-sm">
                  <p data-testid="workflow-click-hint">
                    {t("settings.workflow.edit.clickHint")}
                  </p>
                  {saysAbove && said(true)}
                </OneOf>
              )}
            </WorkflowPicture>
          )}
          {view && (
            <div className="text-sm text-ink-2" data-testid="workflow-pieces">
              <p>{t("settings.workflow.pieces.heading")}</p>
              <ul className="list-disc ps-5">
                <li>{ruleLine(t, "text", view.pieces.text)}</li>
                <li>{ruleLine(t, "context", view.pieces.context)}</li>
              </ul>
            </div>
          )}
          {view && editing && (
            <div className="space-y-3 border-t border-line pt-3">
              <div className="flex flex-wrap items-center gap-2">
                <p className="font-semibold text-sm">
                  {t("settings.workflow.edit.heading")}
                </p>
                {editing.editable && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      asksFirst ? setAsking(true) : void inLine(startOver)
                    }
                  >
                    {t("settings.workflow.edit.startOver")}
                  </Button>
                )}
                {before.button}
              </div>
              {asking && (
                <div
                  className="flex flex-wrap items-center gap-2 text-sm"
                  role="alertdialog"
                  aria-label={askText}
                >
                  <span>{askText}</span>
                  <Button
                    size="sm"
                    onClick={() => {
                      setAsking(false);
                      void inLine(startOver);
                    }}
                  >
                    {isDefaults
                      ? t("settings.workflow.edit.startOverYes")
                      : t("settings.workflow.edit.startOverProfileYes")}
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => setAsking(false)}
                  >
                    {t("settings.workflow.edit.cancel")}
                  </Button>
                </div>
              )}
              {before.question}
              {editing.editable && (
                <WorkflowTemplates
                  onApply={(tp) => void inLine(() => applyTemplate(tp))}
                />
              )}
              {saysBelow && said(false)}
              {!editing.editable ? (
                <p className="text-sm text-ink-2">
                  {t("settings.workflow.edit.notEditable")}
                </p>
              ) : (
                <>
                  {editing.changed && !editing.runs && (
                    <p className="text-sm text-error">
                      {t("settings.workflow.edit.notRunning")}
                    </p>
                  )}
                  {os === "linux" && (
                    <p className="text-sm text-ink-2">
                      {t("settings.workflow.edit.linuxEnds")}
                    </p>
                  )}
                  <WorkflowEditor
                    editing={editing}
                    drawn={drawn}
                    onEdit={onEdit}
                  />
                </>
              )}
            </div>
          )}
          {view && editing?.editable && (
            <div className="border-t border-line pt-3">
              <WorkflowDefaults
                scope={scope}
                editing={editing}
                os={os}
                onEdit={onEdit}
              />
            </div>
          )}
          {view && (
            <ul
              className="text-sm text-ink-2 space-y-1"
              data-testid="workflow-notes"
            >
              {notes.map((note, i) => (
                <li key={i}>{note}</li>
              ))}
              <li>{t("settings.workflow.commands")}</li>
            </ul>
          )}
          {view && appKeys.length > 0 && (
            <div className="text-sm text-ink-2" data-testid="workflow-app-keys">
              <p>{t("settings.general.appShortcuts")}</p>
              <ul className="list-disc ps-5">
                {appKeys.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </div>
          )}
          {drawn && (
            <WorkflowList
              drawn={drawn}
              onChoose={clickable ? open : undefined}
              onFocused={setFocused}
            />
          )}
        </div>
      </SettingsGroup>
      {/* When a dictation is post-processed (on request, always, never):
          the workflow's ends read it as the lists do, and the page Post
          Process no longer has it. */}
      <PostProcessWhen />
    </div>
  );
};
