import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { runningPromptNames } from "@/lib/promptLibrary";
import { useScopePlace } from "@/hooks/useScopedDraft";
import { useWorkflowCircleNow } from "@/hooks/useWorkflowCircleNow";
import { useRecordingNow } from "@/hooks/useRecordingNow";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useOsType } from "@/hooks/useOsType";
import { jumpWaits } from "@/lib/settingJump";
import type { PromptOrderEntry } from "@/bindings";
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
import { useSettings } from "@/hooks/useSettings";
import { thisWindow } from "@/lib/thisWindow";
import { sizeOf } from "@/lib/windowSize";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  WorkflowDefaults,
  useRowText,
  type LookedFor,
} from "./WorkflowDefaults";
import {
  DEFAULTS_ROWS,
  type DefaultsRow,
  type DefaultsTab,
} from "./defaultsTable";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { useSettingHunt } from "@/stores/settingHuntStore";
import { entryInWorkflow } from "@/lib/settingsIndex";
import { locationKey, scopePage } from "@/lib/navigation";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import type { AddedExit } from "./NewCommandField";
import type { OwnRelease } from "./sharedWays";
import type { Releasing } from "./StateExitField";
import { BoxField, type FieldProps, type Opened } from "./BoxField";
import { NotDoneYet } from "./notDoneYet";
import { boxOf, circleOf, isSame, type Chosen } from "./followPicture";
import { CircleField } from "./CircleField";
import { FindPart } from "./FindPart";
import { commandsOf, CommandRows } from "./CommandRows";
import { Endless, endlessIn } from "./endless";
import { isStart } from "./circleFacts";
import { alongInWords, drawnName, drawnTitle } from "./circleNames";
import { FieldOpening, useFormWaits } from "./newExitDrafts";
import { BegunLine } from "./BegunLine";
import { partName, useBegunFields, waitsForKey } from "./useBegunFields";
import { OneOf } from "./OneOf";
import { wayInWords } from "./circleNames";
import { circleNumbered } from "./pictureWalk";
import { usePreviousWorkflow } from "./PreviousState";
import { useDrawnWorkflow } from "./useDrawnWorkflow";
import { usePictureKeys } from "./usePictureKeys";
import { leaveField } from "@/lib/fieldSaves";
import { unseenPressOf } from "./unseenPress";
import { useWorkflowChanges } from "./useWorkflowChanges";
import { exitEvent } from "./wayWords";
import { WorkflowBar, type Panel } from "./WorkflowBar";
import { WorkflowField } from "./WorkflowField";
import { WorkflowPanel } from "./WorkflowPanel";
import { KeepsHeight } from "./KeepsHeight";
import { notRunningSentence } from "./notRunning";
import { Said, WorkflowMessages } from "./WorkflowMessages";
import { hintSentence, leftOutSentence, ruleLine } from "./workflowSentences";
import { StartingPoints } from "./StartingPoints";
import { DeadEndLine } from "./DeadEndLine";
import {
  circlesWarnedOf,
  deadEndsDrawn,
  mendable,
  warningSentence,
  withoutEndNote,
} from "./withoutEnd";
import { stepByTab } from "./tabOrder";

/** The page "Workflow" of the scope `scopeKey` is, as the windows name it. */
const pageOfScope = (scopeKey: string): string =>
  locationKey(scopePage(JSON.parse(scopeKey) as Scope, "workflow"));

/** Whether a value has its place in the window of a button above the diagram:
 * the defaults have it on a tab, "Post-Process" its choice. */
const standsBehindButton = (of: { tab?: DefaultsTab; field?: string }) =>
  of.tab !== undefined || of.field === "post_process_mode";

const CLOSED: Opened = {
  steps: [],
  more: false,
  commands: [],
};

/**
 * DanyWhere: the page "Workflow", for the defaults and each profile: what
 * the layer's keys do, as the diagram the user approved, made by the
 * program from the settings as they are (`get_workflow_view`). A click on
 * a box or a circle, or a row of the list, opens the field at it, in which
 * it is changed; what holds for the whole workflow opens with the buttons
 * above the diagram (`WorkflowBar`), and below it stands only one closed
 * row, the diagram as a list.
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
  /** Whether the field was opened by keyboard, in the picture or from the
   * list, and how often
   * one was opened: each opening is a field of its own. */
  const [byList, setByList] = useState(false);
  const [openings, setOpenings] = useState(0);
  /** As `openings`, but the same where the field is opened again at the part
   * it is open at or where something is begun: that stays
   * (`newExitDrafts.ts`). */
  const [opening, setOpening] = useState(0);
  const lastOpening = useRef(0);
  const newOpening = () => setOpening((lastOpening.current += 1));
  /** Whether it was opened by a click on its box or circle, which then stays
   * under the pointer. */
  const [clicked, setClicked] = useState(false);
  /** Whether it was opened to add an exit, whose form then has the focus. */
  const [adding, setAdding] = useState(false);
  // The box whose field was open before, by its entries.
  const [cameFrom, setCameFrom] = useState<readonly string[]>([]);
  /** The key whose release that form is for, where it was asked for so. */
  const [releasing, setReleasing] = useState<Releasing | null>(null);
  /** What a button above the diagram opened. */
  const [panel, setPanel] = useState<Panel | null>(null);
  /** The value one looks for in the defaults. */
  const [lookedFor, setLookedFor] = useState<LookedFor | undefined>(undefined);
  const opener = useRef<HTMLElement | null>(null);
  const target = useRef<((circle: number) => void) | null>(null);
  useEffect(() => {
    setPicking(false);
    setOpened(CLOSED);
    setPanel(null);
  }, [scopeKey]);

  // A jump, from the page "Profile" or a button that leads to a setting, to a
  // value that stands behind a button above the diagram goes the way of the
  // search in the settings, which finds the value under the defaults too.
  const jump = useSettingJump((state) => state.jump);
  useEffect(() => {
    const of: Scope = JSON.parse(scopeKey);
    if (!jump || !jumpWaits(jump, Date.now())) return;
    const entry = entryInWorkflow(jump.field);
    if (!entry || !standsBehindButton(entry)) return;
    const profileId = of.kind === "profile" ? of.id : null;
    const { claim } = useSettingJump.getState();
    if (!claim(profileId, [jump.field], jump.entry)) return;
    useSettingHunt
      .getState()
      .begin({ entry, location: scopePage(of, "workflow") });
  }, [jump, scopeKey]);
  // What is looked for opens what holds it; its row shows itself
  // (`hooks/useFoundSetting.ts`).
  const hunt = useSettingHunt((state) => state.hunt);
  useEffect(() => {
    if (!hunt || hunt.page !== pageOfScope(scopeKey)) return;
    if (!standsBehindButton(hunt)) return;
    setLookedFor(hunt.tab && { tab: hunt.tab, field: hunt.field });
    setPanel(hunt.tab ? "defaults" : "postProcess");
  }, [hunt, scopeKey]);

  // A step's own values in the picture, named as the field of the
  // defaults names them (W11).
  const labels = useValueLabels();
  const rowText = useRowText();
  const storedSettings = useSettingsStore((state) => state.settings);
  const windowZoom = useSettings().getSetting("window_zoom");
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
    addedNow,
    stand,
    setStand,
    begunFields,
    setBegunFields,
    begunFieldsNow,
    lost,
    goTo,
    toRest,
    standAtChosen,
    behind,
    begin,
    renamedAs,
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

  /** The picture, for the keyboard's way back to it. */
  const picture = useRef<HTMLDivElement>(null);
  /** How often "Find" led to a part of it, and its field. */
  const [found, setFound] = useState(0);
  const findField = useRef<HTMLInputElement>(null);
  const toPicture = useCallback(
    () => picture.current?.focus({ preventScroll: true }),
    [],
  );
  /** The last thing pressed was the mouse. */
  const byMouse = useRef(false);
  useEffect(() => {
    const note = ({ type }: Event) => {
      byMouse.current = type === "pointerdown";
    };
    window.addEventListener("pointerdown", note, true);
    window.addEventListener("keydown", note, true);
    return () => {
      window.removeEventListener("pointerdown", note, true);
      window.removeEventListener("keydown", note, true);
    };
  }, []);
  /** Where what had the focus is gone, the picture takes it, so that the keys
   * go on there; unmarked after the mouse, as after a press in it. */
  const keepFocus = useCallback(() => {
    const on = document.activeElement;
    const el = picture.current;
    const isLost = (on: Element) => on.matches(":disabled, [inert] *");
    if (!el || (on && on !== document.body && !isLost(on))) return;
    if (byMouse.current) el.dataset.pressed = "";
    toPicture();
  }, [toPicture]);
  /** Whether the field is open, and by keyboard, as of the last drawing. */
  const openNow = useRef(false);
  const listNow = useRef(false);
  const chosenNow = useRef(chosen);
  chosenNow.current = chosen;
  /** Keeps what is begun in the field that closes (`useBegunFields`). */
  const keepBegun = useRef((): boolean => false);
  listNow.current = byList;
  /** Closes the field; the focus goes back to the picture or the list's
   * button it was opened with. */
  const close = useCallback(() => {
    keepBegun.current();
    setChosen(null);
    setPicking(false);
    setOpened(CLOSED);
    // The list's button of the part it is at now, which may stand in another
    // row than the one pressed. The box an exit added got opened by itself:
    // no button stands for it.
    const at = chosenNow.current;
    const button =
      opener.current?.dataset.opens &&
      document.querySelector<HTMLElement>(
        `[data-opens="${at?.kind} ${at?.kind === "box" ? at.k : at?.id}"]`,
      );
    const from =
      (button || opener.current) ??
      (openNow.current && listNow.current ? picture.current : null);
    opener.current = null;
    from?.focus({ preventScroll: from === picture.current });
  }, [setChosen]);
  const {
    message,
    sayWent,
    quiet,
    onPanelEdit,
    onCommandEdit,
    onFieldEdit,
    undo,
    undoable,
    undoEnded,
    applyTemplate,
    restorePrevious,
    startOver,
  } = useWorkflowChanges({
    scopeKey,
    os,
    picture: {
      behind,
      begin,
      renamedAs,
      refuse,
      unmark,
      readAgain,
      // The one who chose another workflow goes on in it.
      toRest: () => {
        toRest();
        toPicture();
      },
      forgetBegun: () => setBegunFields([]),
    },
    close,
    nameAlong: (circles, exits) =>
      alongInWords({ circles, exits }, editing?.exits ?? [], drawn, os, t),
    opening,
    unseenOf: (ids) => {
      const found = editing && drawn && unseenPressOf(editing, drawn, ids);
      return found && { n: found.n, press: exitEvent(found.press, os, t) };
    },
    boxesOf: (ids) => {
      const boxes = (drawn?.boxes ?? []).filter((box) =>
        box.exits.some((id) => ids.includes(id)),
      );
      const [first] = boxes;
      return {
        boxes: boxes.length,
        keys: first?.key ?? null,
        isStart: boxes.length === 1 && isStart(first, editing),
      };
    },
  });
  const place = useScopePlace();
  const begunAt = useBegunFields({
    place,
    os,
    drawn,
    editing: shown?.editing ?? null,
    picture: { chosen, begunFields, setBegunFields, begunFieldsNow, lost },
    open: { opening, opened },
    sayWent,
  });
  keepBegun.current = begunAt.keep;
  /** The person closes the field, also without saying what comes next of a key
   * added in it. */
  const dismiss = () => {
    close();
  };
  /** How often the field went on to another part by what was pressed in it:
   * it stays where it is on the screen (`WorkflowPicture`). */
  const [goesOn, setGoesOn] = useState(0);
  const goOn = () => setGoesOn((n) => n + 1);
  /** The picture a box was added in, until its own is there. */
  const [addedIn, setAddedIn] = useState<typeof drawn>(null);
  const waitsForBox = drawn !== null && addedIn === drawn;
  const drawnNow = useRef(drawn);
  drawnNow.current = drawn;
  // "Add", which had the focus, went with the form of the new box.
  useLayoutEffect(() => {
    if (waitsForBox) keepFocus();
  }, [waitsForBox, keepFocus]);
  // Its form stays until the box is there, or a picture without it.
  useLayoutEffect(() => {
    if (addedIn === null || addedIn === drawn) return;
    setAddedIn(null);
    setOpened(CLOSED);
    setAdding(false);
    setReleasing(null);
  }, [addedIn, drawn]);
  /** `stillSays`: the field opens by the change just made, and what the page
   * says of that stays. */
  const open = (next: Chosen, from: HTMLElement | null, stillSays = false) => {
    const stays = isSame(next, openAt);
    if (!stays) keepBegun.current();
    const kept = stays ? null : begunAt.takeUp(next);
    opener.current = from;
    setByList(from !== null);
    setClicked(from === null);
    setAddedIn(null);
    setAdding(false);
    setReleasing(null);
    setOpenings((n) => n + 1);
    const last = boxOf(drawn, chosen);
    if (last && !stays) setCameFrom(last.exits);
    if (kept) setOpening(kept.opening);
    else if (!stays) newOpening();
    setPicking(false);
    setOpened(kept?.opened ?? CLOSED);
    if (!stillSays) quiet();
    setChosen(next);
  };
  /** Opens the field at a circle to add an exit there; `inSight`: it was
   * pressed at the circle, which stays under the pointer. From a box the
   * keyboard stays at that one, as it does for every key. */
  const openToAdd = (
    circle: Chosen,
    inSight: boolean,
    release: Releasing | null = null,
  ) => {
    // The "+" takes no focus: a name being typed is stored all the same.
    leaveField();
    if (inSight) setStand({ at: circle, came: [] });
    open(circle, byMouse.current ? null : picture.current);
    setClicked(inSight);
    setAdding(true);
    setReleasing(release);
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
    ...(view && drawn && shown?.scopeKey === scopeKey
      ? (["find"] as const)
      : []),
  ];
  const openPanel = panel && panels.includes(panel) ? panel : null;

  // Where no key is heard the picture is the workflow the page changes too,
  // so its boxes and circles open there as well.
  const inPicture = shown?.scopeKey === scopeKey ? shown : null;
  const warned = useMemo(
    () =>
      drawn && inPicture?.view
        ? circlesWarnedOf(drawn, inPicture.view)
        : undefined,
    [drawn, inPicture?.view],
  );
  const clickable = !!drawn && !!inPicture?.editing?.editable;
  const why = useMemo(
    () =>
      new Map(
        (drawn && inPicture?.view ? drawn.states : []).flatMap((state) => {
          const says = warningSentence(
            drawn!,
            inPicture!.view!,
            state,
            t,
            clickable,
          );
          return says ? [[state.id, says] as const] : [];
        }),
      ),
    [drawn, inPicture?.view, clickable, t],
  );
  const stopped = useMemo(
    () =>
      new Map(
        (drawn?.boxes ?? []).flatMap((box) => {
          const says = notRunningSentence(box, { drawn: drawn!, os, t });
          return says ? [[box.k, says] as const] : [];
        }),
      ),
    [drawn, os, t],
  );
  const endless = useMemo(() => endlessIn(inPicture?.view), [inPicture?.view]);
  const deadEnds = useMemo(
    () =>
      drawn && inPicture?.view ? deadEndsDrawn(drawn, inPicture.view) : [],
    [drawn, inPicture?.view],
  );
  const goals = useMemo(
    () =>
      drawn && inPicture?.view
        ? mendable(drawn, inPicture.view, deadEnds)
        : deadEnds,
    [drawn, inPicture?.view, deadEnds],
  );
  const circleNow = useWorkflowCircleNow();
  const recording = useRecordingNow();
  // Where the workflow shown here is, while its keys are the ones that apply.
  const nowHere =
    circleNow?.layer === (isDefaults ? "default" : scope.id) ? circleNow : null;
  // With the field goes the choice of a target: closed, opened at another
  // part, its part gone, the page turned to another profile or left; and with
  // its part what was begun in it. One the picture doesn't show for now, as it
  // couldn't be read or drawn, is still open; at a workflow this build can't
  // change none is.
  const openedAs =
    chosen && inPicture?.editing?.editable !== false ? chosen.kind : null;
  const { isGone } = begunAt;
  useEffect(() => {
    if (openedAs === null) return;
    return () => {
      isGone(opening);
      setPicking(false);
    };
  }, [place, opening, openedAs, isGone]);
  const openingNow = useRef(opening);
  openingNow.current = opening;
  // The steps opened in it are the same ones where they stand otherwise now.
  useLayoutEffect(() => {
    const now = inPicture?.steps;
    // A form there names its actions by their place.
    if (now?.some((to, at) => to !== at)) isGone(openingNow.current);
    if (now)
      setOpened((was) => ({
        ...was,
        steps: was.steps.flatMap((at) => now[at] ?? []),
      }));
  }, [inPicture, isGone]);
  /** Whether the field drawn now is still the one that is open: a change made
   * in it may be stored only after the person opened another. */
  const isStill = () => openingNow.current === opening;
  /** No target is chosen any more: the keyboard is at the box again. */
  const stopPicking = () => {
    setPicking(false);
    standAtChosen();
  };
  const onPick = (picked: Chosen | null) => {
    if (!drawn || !clickable) return;
    if (picking) {
      const circle = circleOf(drawn, picked);
      if (circle) target.current?.(circle.circles[0]);
      return;
    }
    if (picked) {
      setStand({ at: picked, came: [] });
      open(picked, null);
    } else dismiss();
  };

  const box = clickable ? boxOf(drawn, chosen) : undefined;
  const circle = clickable ? circleOf(drawn, chosen) : undefined;
  const openAt = box || circle ? chosen : null;
  /** An exit begun in the field, which ends what was said of the change
   * before it. */
  const begun = useFormWaits(place, opening);
  /** The field holds the form of a new box: opened for one, or for a state at
   * which one is begun. */
  const adds = adding || (!!circle && begun && waitsForKey(place, opening));
  useLayoutEffect(() => {
    if (begun) quiet();
  }, [begun, quiet]);
  /** How much in the field isn't made or stored yet (`useNotDoneYet`). */
  const [notDone, setNotDone] = useState(0);
  const notDoneYet = useCallback(() => {
    quiet();
    setNotDone((n) => n + 1);
    return () => setNotDone((n) => n - 1);
  }, [quiet]);
  // What came of a change is said once: over the page while something is
  // open there, at the commands in the picture's place, in the field it was
  // made in, else above the diagram. There too while the field holds an exit
  // that waits for "Add", the one it was opened for or one begun, or what isn't
  // done yet: "Saved." below that one would be read as its own.
  const waits = adds || begun || notDone > 0;
  const saidIn = openPanel
    ? "panel"
    : message?.inCommands
      ? "commands"
      : openAt && message?.opening === opening && (message.refused || !waits)
        ? "field"
        : "above";
  const takes = !clickable ? "none" : picking ? "circles" : "all";
  /** The prompts a step takes that names none, as the layer has them. */
  const promptsOf = (): string => {
    const values =
      storedSettings &&
      scopeValues(storedSettings as unknown as LayeredSettings, scope);
    return runningPromptNames(
      storedSettings?.post_process_prompts ?? [],
      (values?.post_process_prompt_order ?? []) as PromptOrderEntry[],
    ).join(t("settings.workflow.steps.separator"));
  };
  const showPanel = (next: Panel) => {
    quiet();
    setPanel(next);
  };
  const onFound = (at: Chosen) => {
    if (openAt) close();
    goTo(at);
    setFound((n) => n + 1);
    setPanel(null);
  };
  // Once "Find" is closed and gave the focus back to where it was before.
  useEffect(() => {
    const el = picture.current;
    if (!found || !el) return;
    // The field that closed may have given it the focus as after a press in
    // it, for which nothing is brought in sight.
    if (document.activeElement === el) el.blur();
    toPicture();
  }, [found, toPicture]);
  const pictureKeys = usePictureKeys({
    drawn,
    view: inPicture?.view,
    editing: inPicture?.editing,
    scope,
    os,
    takes,
    stand,
    setStand,
    onOpen: (at) => open(at, picture.current),
    onAdd: (at) => openToAdd(at, false),
    onLeave: () => {
      if (openAt) dismiss();
    },
    onEdit: onFieldEdit,
    onTake: (at) => onPick(at),
    onFind: () => showPanel("find"),
  });
  const fieldProps = (): FieldProps => ({
    editing: inPicture!.editing!,
    drawn: drawn!,
    scope,
    os,
    onEdit: onFieldEdit,
    picking,
    onPicking: (on) => {
      // What was said of the change before is no word on the target.
      if (on) {
        quiet();
        // The keyboard chooses too, from the circle it leads to now.
        const now = box
          ? circleNumbered(drawn!, box.to)
          : circleOf(drawn, chosen);
        if (now) setStand({ at: { kind: "circle", id: now.id }, came: [] });
        toPicture();
      }
      if (on) setPicking(true);
      else stopPicking();
    },
    onTarget: (take) => {
      target.current = take;
    },
    onCapturing: setCapturing,
    onClose: () => {
      if (isStill()) close();
    },
  });
  openNow.current = openAt !== null;
  // A field that closes takes along what had the focus in it, however it was
  // opened and closed.
  const fieldOpen = openAt !== null;
  const wasOpen = useRef(false);
  useLayoutEffect(() => {
    const closed = wasOpen.current && !fieldOpen;
    wasOpen.current = fieldOpen;
    if (closed) keepFocus();
  }, [fieldOpen, keepFocus]);
  // Undo pressed with nothing left to take back can't be pressed any more, and
  // no key is heard on it.
  useLayoutEffect(() => {
    if (!undoable && document.activeElement?.matches(":disabled")) keepFocus();
  }, [undoable, keepFocus]);
  // The workflow is in the state whose field is open, and no key leads out.
  const stuck =
    !!circle &&
    !!nowHere &&
    circle.circles.includes(nowHere.circle) &&
    deadEnds.some(({ id }) => id === circle.id);
  /** An exit went in at the field: its new box is what opens next. */
  const exitIn = (exit: AddedExit | OwnRelease) => {
    if (!isStill()) return;
    goOn();
    setAddedIn(drawnNow.current);
    // What else is begun in the field stays there, not at what opens next.
    if (keepBegun.current()) newOpening();
    setClicked(false);
    // Also of a form that stood there only because one was begun in it.
    setAdding(adds);
    added(exit);
  };
  /** Opens a new box at a state: the one where `release` is let go of, or an
   * empty one. */
  const newBoxAt = (at: { id: number }, release: Releasing | null) => {
    goOn();
    openToAdd({ kind: "circle", id: at.id }, false, release);
  };
  const field = (box || circle) && (
    <WorkflowField
      key={openings}
      title={
        box
          ? t("settings.workflow.edit.boxIn", {
              // What one clicked, as it stands there.
              event: box.event,
              circle: drawnName(box.from, drawn!, t, "in"),
            })
          : adds
            ? t("settings.workflow.edit.addFrom", {
                circle: drawnName(circle!.number, drawn!, t, "in"),
              })
            : drawnTitle(circle!.number, drawn!, t)
      }
      draft={adds}
      onClose={dismiss}
      line={
        picking
          ? {
              text: t("settings.workflow.edit.picking"),
              onStop: stopPicking,
            }
          : null
      }
      // What lies over the page has Escape first.
      capturing={capturing || openPanel !== null}
      takesFocus={byList && !adding && !waitsForBox}
      waits={waitsForBox}
      message={saidIn === "field" ? message : null}
      busy={drawing ? t("settings.workflow.drawing.busy") : null}
    >
      {(adds || !!box?.exits.length) && (
        <p className="font-semibold text-ink-2" data-testid="workflow-kept">
          {!adds && notDone > 0
            ? "\u00a0"
            : t(`settings.workflow.form.${adds ? "notSaved" : "savedAtOnce"}`)}
        </p>
      )}
      <p className="text-xs text-ink-2" data-testid="workflow-layer">
        {t(
          `settings.workflow.layer.${isDefaults ? "defaults" : inPicture!.view!.follows_defaults ? "follows" : "own"}`,
        )}
      </p>
      {inPicture!.view!.keys_unheard && (
        <p className="text-ink-2" data-testid="workflow-unheard">
          {t(`settings.workflow.unheard.${inPicture!.view!.keys_unheard}`)}
        </p>
      )}
      <NotDoneYet.Provider value={notDoneYet}>
        {box ? (
          <BoxField
            {...fieldProps()}
            box={box}
            notesOf={(of) =>
              inPicture!
                .view!.hints.filter((hint) =>
                  of.exits.includes(hint.exit ?? ""),
                )
                .map((hint) => hintSentence(hint, os, t, isDefaults))
            }
            prompts={inPicture!.view!.prompts}
            valueWords={valueWords}
            opened={opened}
            onOpened={setOpened}
            endless={({ id }) => warned?.has(id) ?? false}
            cameFrom={cameFrom}
            onOwnRelease={exitIn}
            onAddRelease={(at, keys) => newBoxAt(at, { keys })}
            onRemoved={() => {
              if (!isStill()) return;
              // What is missing now is said at the state the box was in.
              const at = circleNumbered(drawn!, box.from);
              goOn();
              if (at)
                open(
                  { kind: "circle", id: at.id },
                  byMouse.current ? null : picture.current,
                  true,
                );
              else close();
            }}
            onUndo={undoable ? () => void undo() : null}
          />
        ) : (
          <CircleField
            {...fieldProps()}
            circle={circle!}
            prompts={inPicture!.view!.prompts}
            valueWords={valueWords}
            warning={warningSentence(
              drawn!,
              inPicture!.view!,
              circle!,
              t,
              true,
            )}
            stuck={stuck}
            adding={adds}
            releasing={releasing}
            onAdd={(release) => newBoxAt(circle!, release)}
            onOpen={(at) => {
              setStand({ at, came: [] });
              open(at, byMouse.current ? null : picture.current);
            }}
            commandsOpen={opened.commands}
            onCommandsOpen={(commands) => setOpened({ ...opened, commands })}
            onUndo={undoable ? () => void undo() : null}
            onCancel={() => {
              if (!isStill()) return;
              dismiss();
            }}
            onAdded={exitIn}
          />
        )}
      </NotDoneYet.Provider>
    </WorkflowField>
  );

  /** To what was begun first of what waits; what is begun in the field open
   * now waits behind the others then. */
  const toBegun = () => {
    const [{ at, opening }] = begunAt.waiting;
    setStand({ at, came: [] });
    if (at.kind === "circle" && waitsForKey(place, opening))
      openToAdd(at, false);
    else open(at, byMouse.current ? null : picture.current);
  };
  const begunLine = clickable && begunAt.waiting.length > 0 && (
    <BegunLine
      what={begunAt.waiting.map(({ at }) => partName(at, drawn!, os, t))}
      onGo={toBegun}
    />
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
        ...withoutEndNote(view, t),
        ...view.left_out.map((entry) => leftOutSentence(entry, os, t)),
        // One that each of several boxes says stands here once.
        ...new Set(
          view.hints
            .filter(
              ({ code }) => deadEnds.length === 0 || code !== "no-way-to-rest",
            )
            .map((hint) => hintSentence(hint, os, t, isDefaults)),
        ),
      ]
    : [];

  return (
    <div
      className="w-full space-y-6"
      onKeyDown={os === "macos" ? stepByTab : undefined}
    >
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
            undoEnded={undoEnded}
            onUndo={() => {
              // On macOS a press of the mouse gives no button the keys.
              keepFocus();
              void undo();
            }}
            panels={panels}
            onOpen={(next) => {
              setLookedFor(undefined);
              showPanel(next);
            }}
          />
          <KeepsHeight still={!!field} className="space-y-3 empty:hidden">
          {view && (
            <WorkflowMessages
              states={states}
              notes={notes}
              clickable={clickable}
              begun={begunLine}
              message={saidIn === "above" ? message : null}
              drawing={!!drawn && !field && drawing}
            />
          )}
          {drawn && (
            <DeadEndLine
              drawn={drawn}
              dead={deadEnds}
              goals={goals}
              at={stand?.at ?? null}
              // A recording runs in another state than the one it came from.
              now={recording ? null : nowHere}
              quiet={!!field}
              onGo={(at) => {
                if (!clickable) return onFound(at);
                goTo(at);
                open(at, picture.current);
              }}
            />
          )}
          </KeepsHeight>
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
              {saidIn === "commands" && (
                <Said message={message} drawing={drawing} />
              )}
            </div>
          )}
          {view && drawn && (
            <WorkflowPicture
              drawn={drawn}
              of={shown!.scopeKey}
              stage={sizeOf(windowZoom, thisWindow()) / 100}
              moved={shown!.moved}
              label={t("settings.workflow.picture.label")}
              takes={takes}
              onPick={onPick}
              onMissing={({ from, key }) => {
                const at = drawn?.states.find(({ number }) => number === from);
                if (at) newBoxAt(at, { keys: key });
              }}
              onAdd={(at) => openToAdd(at, true)}
              chosen={openAt}
              changed={changed}
              warned={warned}
              why={why}
              stopped={stopped}
              focused={focused}
              stand={stand?.at ?? null}
              found={found}
              frameRef={picture}
              {...pictureKeys}
              field={
                <FieldOpening.Provider value={opening}>
                  <Endless.Provider value={endless}>{field}</Endless.Provider>
                </FieldOpening.Provider>
              }
              opened={`${openings} ${opened.steps.join(",")} ${opened.more} ${opened.commands.join(",")}`}
              narrow={picking}
              bring={!clicked}
              added={addedNow}
              goesOn={goesOn}
              waits={waitsForBox}
            />
          )}
          {drawn && (
            <WorkflowList
              drawn={drawn}
              warning={(circle) =>
                inPicture?.view
                  ? warningSentence(drawn, inPicture.view, circle, t, clickable)
                  : null
              }
              onChoose={clickable ? open : undefined}
              onAdd={(at) => openToAdd(at, false)}
              onFocused={setFocused}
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
                : openPanel === "find"
                  ? t("settings.workflow.bar.find")
                  : t("settings.postProcessing.mode.title")
          }
          large={openPanel === "defaults" && !!editing?.editable}
          list={openPanel === "find"}
          initialFocusRef={openPanel === "find" ? findField : undefined}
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
                lookedFor={lookedFor}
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
          {openPanel === "find" && inPicture?.view && drawn && (
            <FindPart
              drawn={drawn}
              view={inPicture.view}
              prompts={promptsOf()}
              os={os}
              fieldRef={findField}
              onChoose={onFound}
            />
          )}
        </WorkflowPanel>
      )}
    </div>
  );
};
