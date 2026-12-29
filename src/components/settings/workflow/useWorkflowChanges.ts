/**
 * DanyWhere: the changes the page "Workflow" makes, one after the other
 * (`inTurn`), what came of the last one, and undo, which lives as long as
 * the page, per layer. A change is checked and stored by the core
 * (`edit_workflow` and the commands beside it).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type JsonValue,
  type PlannedChange,
  type PreviousWorkflow,
  type Result,
  type Template,
} from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import { inTurn } from "@/lib/inTurn";
import { keyCaptureRuns } from "@/lib/keyCapture";
import {
  placeOfScope,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import { wantsUndo } from "@/lib/windowKeys";
import { forgetDrafts } from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  askBeforeReplacing,
  bringsBack,
  sayWhoHolds,
  useWorkflowGuard,
} from "@/stores/workflowGuardStore";
import type { Renamed } from "./followPicture";
import { NEW_EXIT_DRAFTS } from "./newExitDrafts";
import { blockedSentence } from "./PreviousState";
import type { useDrawnWorkflow } from "./useDrawnWorkflow";
import {
  refusalSentence,
  staysSentence,
  toldSentence,
  type Along,
  type Said,
  type WorkflowEdit,
} from "./workflowEdits";
import { keysOf } from "./workflowSentences";

/** One entry of the page's undo: a change of the workflow handed back by
 * `edit_workflow`, or what brings back whole workflows with their lists and
 * mode (`undo_workflow_template`): a template's, a change's that replaced a
 * changed one, or the one a state brought back took the place of. */
type Undo = (
  | { edit: JsonValue; renamed: Renamed | null }
  | { replaced: JsonValue }
) & {
  /** Its change belongs to the one before it: both are one step. */
  goesOn?: boolean;
};

/** Of `undos`, those one press of "Undo" takes, oldest first. */
const lastStep = (undos: Undo[]): Undo[] =>
  undos.slice(Math.max(0, undos.map((one) => !one.goesOn).lastIndexOf(true)));

/** The key that starts a spoken instruction from rest in every template
 * (`danywhere_core::workflow::templates::INSTRUCTION_FROM_REST`). */
const INSTRUCTION_FROM_REST = "ctrl+shift+i";

/** What the program turns an undo down with once anything it writes over,
 * in any of its layers, is otherwise than the change left it
 * (`danywhere_core::workflow::stored::since::CHANGED_SINCE`): that may be
 * newer than what this window has read, or be in a layer it doesn't show. */
const CHANGED_SINCE = "changed-since";

/** What a key is turned down with that would leave an end nobody hears on
 * Linux (`danywhere_core::workflow::view::END_NOT_ON_LINUX`). */
const NOT_ON_LINUX = "end-not-on-linux:";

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
    : { layers: [], follows: [], undo: [] };

/** Whether `change` is made in the layer named by `scopeKey`. */
const isMadeIn = (change: PlannedChange, scopeKey: string): boolean => {
  const scope: Scope = JSON.parse(scopeKey);
  if ("scope" in change)
    return placeOfScope(change.scope) === placeOfScope(scope);
  if ("id" in change) return scope.kind === "profile" && scope.id === change.id;
  return scope.kind === "defaults";
};

/** The key an edit gives another name, everywhere or at some boxes; `keyOf`:
 * the key those are on. */
const renamedBy = (
  edit: WorkflowEdit,
  keyOf: (exits: string[]) => string | null,
): Renamed | null => {
  if (edit.op === "rename_key") return { from: edit.from, to: edit.to };
  if (edit.op !== "change_key") return null;
  const from = keyOf(edit.exits);
  return from === null ? null : { from, to: edit.keys, only: edit.exits };
};

/** Where on the page a change is made: in the field at a box or circle, in
 * what a button above the diagram opened, or at the commands from outside
 * in the place of a picture that can't be drawn. */
type Place = "field" | "panel" | "commands";

/** What came of the last change; `inCommands` where it was made at the
 * commands from outside in the picture's place, below what else says it,
 * and is answered there. */
export interface Message extends Said {
  refused: boolean;
  inCommands?: boolean;
  /** Puts every other box on the key too that one just got; there only where
   * others are still on its old one and the program would take it. */
  thereToo?: () => void;
}

/** What the picture says of some boxes. */
export interface OnKey {
  boxes: number;
  keys: string | null;
  isStart: boolean;
}

interface Asked {
  scopeKey: string;
  os: OSType;
  /** Where the picture is told of a change (`useDrawnWorkflow`). */
  picture: Pick<
    ReturnType<typeof useDrawnWorkflow>,
    | "behind"
    | "begin"
    | "renamedAs"
    | "refuse"
    | "unmark"
    | "readAgain"
    | "toRest"
  >;
  /** These circles and exits in words, as they stood before a change. */
  nameAlong: (circles: number[], exits: string[]) => Along;
  /** The boxes these exits are drawn as: how many, the key they are on, and
   * whether all there is is a start at rest. */
  boxesOf: (ids: string[]) => OnKey;
  /** Closes the field: another workflow took this one's place. */
  close: () => void;
}

export const useWorkflowChanges = ({
  scopeKey,
  os,
  picture: { behind, begin, renamedAs, refuse, unmark, readAgain, toRest },
  close,
  nameAlong,
  boxesOf,
}: Asked) => {
  const { t, i18n } = useTranslation();
  const { language } = i18n;
  // As the page shows them when a change is made.
  const nameNow = useRef(nameAlong);
  nameNow.current = nameAlong;
  const boxesNow = useRef(boxesOf);
  boxesNow.current = boxesOf;
  const [message, setMessage] = useState<Message | null>(null);
  // Undo for the page's session, per layer: each entry the change that
  // undoes one (`Done.undo`), or what takes a template back, newest last.
  const [undos, showUndos] = useState<Undo[]>([]);
  // As they are now, for an undo that waited for the change before it.
  const undosNow = useRef<Undo[]>([]);
  const setUndos = useCallback((next: (before: Undo[]) => Undo[]) => {
    undosNow.current = next(undosNow.current);
    showUndos(undosNow.current);
  }, []);
  /** The key added so far of which what comes next is still asked for, in a
   * window of its own: the undo of its first change. What is changed until
   * that is answered goes on from it (`goesOn`). */
  const half = useRef<Undo | null>(null);
  /** The undo of the change that went in last; null where it left none. */
  const latest = useRef<Undo | null>(null);
  // How many changes are under way or wait for their turn.
  const underWay = useRef(0);
  /** A change came while the one before it was still being made, and wasn't:
   * the page says so, also beside what comes of the one before. */
  const tooSoon = useRef<{ inCommands: boolean; at: number } | null>(null);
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
    <R>(change: () => Promise<R>): Promise<R> => {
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
    half.current = null;
    setUndos(() => []);
    setMessage(null);
  }, [scopeKey, setUndos]);

  // An undo puts the whole workflow of then back, with when a dictation was
  // post-processed: once that is stored otherwise, wherever it was chosen,
  // none from before is left. One of the page's own changes may bring it
  // along and leaves them; it is read before that one's turn is over.
  useEffect(() => {
    const read = () =>
      scopeValues(
        (useSettingsStore.getState().settings ?? {}) as LayeredSettings,
        JSON.parse(scopeKey),
      )?.post_process_mode;
    let stored = read();
    return useSettingsStore.subscribe((now, before) => {
      // One still on its way to the program may be refused.
      const asked = Object.values(now.shownValues).some((v) => !v.answered);
      if (asked || now.settings === before.settings) return;
      if (read() !== stored && underWay.current === 0) setUndos(() => []);
      stored = read();
    });
  }, [scopeKey, setUndos]);

  /** An undo was turned down with `code`: true where something changed
   * since is why, and then neither it nor one before it is left, as after a
   * choice this window has read. */
  const overtaken = useCallback(
    (code: string): boolean => {
      if (code !== CHANGED_SINCE) return false;
      if (layer.current === scopeKey) {
        setUndos(() => []);
        setMessage(null);
      }
      return true;
    },
    [scopeKey, setUndos],
  );

  /** Says what came of a change; what it says, or null where that is of a
   * change pressed too soon as well. */
  const say = useCallback(
    (said: string | Said, refused: boolean, inCommands = false) => {
      const { text, end } = typeof said === "string" ? { text: said } : said;
      const second = tooSoon.current;
      const more = second ? ` ${t("settings.workflow.edit.tooSoon")}` : "";
      const message: Message = {
        text: text + more,
        end: end && end + more,
        refused: refused || second !== null,
        inCommands: second ? second.inCommands : inCommands,
      };
      setMessage(message);
      return second ? null : message;
    },
    [t],
  );

  /** Hands `edit` to the core, in its turn (`inLine`); true where it went
   * in, which it says as `saved` where the change gave that. */
  const run = useCallback(
    async (
      edit: JsonValue,
      renamed: Renamed | null,
      from: Place | "undo",
      saved?: string,
    ): Promise<boolean> => {
      const inCommands = from === "commands";
      try {
        const of: Scope = JSON.parse(scopeKey);
        const beside = await askBeside(of, {
          kind: "edit_workflow",
          scope: of,
          edit,
        });
        if (beside === null) return false;
        const [named, on] = [nameNow.current, boxesNow.current];
        /** Puts `all`, the key everywhere, beside what was `said` once the
         * program says that it would take it; else that stands alone. It
         * holds as long as an undo does, which the program sees to, so it
         * waits for no picture; pressed, it is gone, until the person says
         * no to what the page asks then. */
        const offerThereToo = async (said: Message | null, all: JsonValue) => {
          if (!said) return;
          const everywhere = renamed && { from: renamed.from, to: renamed.to };
          const why = await commands.checkWorkflowEdit(of, all);
          if (why !== null) return;
          const offered: Message = {
            ...said,
            thereToo: () => {
              setMessage((now) => (now === offered ? said : now));
              void inLine(() => latestRun.current(all, everywhere, from)).then(
                (done) => {
                  if (!done)
                    setMessage((now) => (now === said ? offered : now));
                },
              );
            },
          };
          setMessage((now) => (now === said ? offered : now));
        };
        const offer = (said: Message | null, all: JsonValue) =>
          void offerThereToo(said, all).catch((error) =>
            console.error("Couldn't check the other boxes:", error),
          );
        begin(renamed, from === "undo");
        const answer = await commands.editWorkflow(JSON.parse(scopeKey), edit);
        if (answer.status === "error") {
          refuse();
          if (from === "undo" && overtaken(answer.error)) return false;
          const says = refusalSentence(
            answer.error,
            t,
            of.kind === "defaults",
            os,
            undefined,
            (exits) => named([], exits).exits,
          );
          // On Linux an end is heard only on a key that starts too: there the
          // boxes go to the new one together, or not at all.
          const together =
            renamed?.only && answer.error.startsWith(NOT_ON_LINUX)
              ? { op: "rename_key", from: renamed.from, to: renamed.to }
              : null;
          const said = say(says, true, inCommands);
          if (together) offer(said, together);
          return false;
        }
        // What was begun since is taken back too.
        if (from === "undo") forgetDrafts(of, "workflow", NEW_EXIT_DRAFTS);
        const { told, undo, stays } = answer.data;
        if (renamed?.only) {
          renamed = { ...renamed, only: stays?.moved };
          renamedAs(renamed);
        }
        readAgain();
        sayWhoHolds(beside);
        if (layer.current !== scopeKey) return true;
        if (from !== "undo") {
          const made: Undo | null =
            undo == null
              ? null
              : {
                  ...(bringsBack(beside)
                    ? { replaced: beside.undo }
                    : {
                        edit: undo,
                        renamed: renamed && {
                          from: renamed.to,
                          to: renamed.from,
                          only: renamed.only,
                        },
                      }),
                  goesOn: half.current !== null,
                };
          latest.current = made;
          if (made) setUndos((before) => [...before, made]);
        }
        const where = stays ? on(stays.exits) : null;
        const others =
          stays && where?.boxes
            ? ` ${staysSentence(where, stays.keys, t, os)}`
            : "";
        const says: string | Said =
          from === "undo"
            ? t("settings.workflow.edit.told.undone")
            : (told.kind === "changed" && saved) ||
              toldSentence(told, t, language, named);
        const { text, end } = typeof says === "string" ? { text: says } : says;
        const said = say(
          { text: text + others, end: end && end + others },
          false,
          inCommands,
        );
        if (stays && others) offer(said, stays.there_too);
        return true;
      } catch {
        refuse();
        say(t("settings.workflow.edit.failed"), true, inCommands);
        return false;
      }
    },
    [
      scopeKey,
      t,
      language,
      os,
      say,
      setUndos,
      begin,
      refuse,
      readAgain,
      renamedAs,
      inLine,
      overtaken,
    ],
  );
  const latestRun = useRef(run);
  latestRun.current = run;
  /** Makes a change of the page. An edit names what stood on the page as a
   * whole (`useDrawnWorkflow`, `behind`): one made before the page shows
   * what the change before it left would take that one back, so it isn't
   * made, and the page says so. */
  const editFrom = useCallback(
    (from: Place) => async (edit: WorkflowEdit, saved?: string) => {
      const inCommands = from === "commands";
      if (underWay.current > 0 || behind(from === "field")) {
        tooSoon.current = { inCommands, at: Date.now() };
        setMessage({
          text: t("settings.workflow.edit.tooSoon"),
          refused: true,
          inCommands,
        });
        return false;
      }
      tooSoon.current = null;
      const renamed = renamedBy(edit, (ids) => boxesNow.current(ids).keys);
      return inLine(() =>
        run(edit as unknown as JsonValue, renamed, from, saved),
      );
    },
    [run, inLine, behind, t],
  );
  const onPanelEdit = useMemo(() => editFrom("panel"), [editFrom]);
  const onCommandEdit = useMemo(() => editFrom("commands"), [editFrom]);
  const onFieldEdit = useMemo(() => editFrom("field"), [editFrom]);

  /** Takes the changes of one step back, the newest first: each undo goes in
   * only where the workflow stands as its change left it. */
  const takeBack = async (step: Undo[]) => {
    if (half.current && step.includes(half.current)) half.current = null;
    for (const one of [...step].reverse()) {
      const done =
        "replaced" in one
          ? await bringBack(one.replaced)
          : await run(one.edit, one.renamed, "undo");
      if (!done) return;
      setUndos((before) => before.filter((other) => other !== one));
    }
  };
  /** Takes the last change back, one still under way too: what it takes
   * back is a whole workflow, so it needs nothing the page shows. */
  const undo = () => inLine(() => takeBack(lastStep(undosNow.current)));

  /** A change of the form of a new exit went in: `asksOn`, the page asks for
   * what comes next with the same key, else the key is whole. */
  const exitAdded = (asksOn: boolean) => {
    if (!asksOn) half.current = null;
    else half.current ??= latest.current;
  };
  /** The person left without saying what comes next: what was added of the
   * key goes too. Not where that was on its way as they left: it went in. */
  const leaveHalf = () => {
    if (!half.current) return;
    const step = lastStep(undosNow.current);
    if (!step.includes(half.current)) return;
    void inLine(async () => {
      const last = undosNow.current[undosNow.current.length - 1];
      if (layer.current === scopeKey && last !== step[step.length - 1]) return;
      await takeBack(step);
    });
  };
  // The page left, or turned to another layer, with the window open.
  const latestLeave = useRef(leaveHalf);
  useEffect(() => {
    latestLeave.current = leaveHalf;
  });
  useEffect(() => () => latestLeave.current(), [scopeKey]);
  // A change beside the diagram, when a dictation is post-processed, that
  // went into this layer's changed workflow, or replaced it after the
  // question: undo brings the workflow back with the choice before.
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
    half.current = null;
    unmark();
    readAgain();
  };
  /** Puts another whole workflow in the layer's place by `make`, which
   * gives back what takes it back, once the page asked: a template's, or
   * the state before. What `make` was refused with, or that it failed
   * (`null`), says `why`. True where it is in place. */
  const replaceWhole = async (
    change: PlannedChange,
    make: () => Promise<Result<JsonValue, string>>,
    done: string,
    why: (code: string | null) => string,
  ): Promise<boolean> => {
    const refused = (code: string | null) => say(why(code), true);
    try {
      const beside = await askBeside(JSON.parse(scopeKey), change);
      if (beside === null) return false;
      const answer = await make();
      if (answer.status === "error") {
        refused(answer.error);
        // What the page showed may be another by now.
        readAgain();
        return false;
      }
      replaced();
      sayWhoHolds(beside);
      if (layer.current !== scopeKey) return true;
      const undone = bringsBack(beside) ? beside.undo : answer.data;
      setUndos((before) => [...before, { replaced: undone }]);
      close();
      toRest();
      say(done, false);
      await useSettingsStore.getState().refreshSettings();
      return true;
    } catch {
      refused(null);
      return false;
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
  /** Brings back what a template, a state brought back or another change
   * replaced; true where it went. */
  const bringBack = async (undone: JsonValue): Promise<boolean> => {
    try {
      const answer = await commands.undoWorkflowTemplate(undone);
      if (answer.status === "error") {
        if (overtaken(answer.error)) return false;
        say(t("settings.workflow.edit.failed"), true);
        return false;
      }
      close();
      say(t("settings.workflow.edit.told.undone"), false);
      replaced();
      await useSettingsStore.getState().refreshSettings();
      return true;
    } catch {
      say(t("settings.workflow.edit.failed"), true);
      return false;
    }
  };
  const startOver = async (): Promise<boolean> => {
    const of: Scope = JSON.parse(scopeKey);
    const beside = await askBeside(of, { kind: "start_over", scope: of });
    if (beside === null) return false;
    try {
      const answer = await commands.startWorkflowOver(of);
      if (answer.status === "error") {
        say(refusalSentence(answer.error, t, of.kind === "defaults", os), true);
        return false;
      }
      sayWhoHolds(beside);
      setUndos(() => []);
      close();
      say(t("settings.workflow.edit.told.startedOver"), false);
      replaced();
      toRest();
      return true;
    } catch {
      say(t("settings.workflow.edit.failed"), true);
      return false;
    }
  };

  return {
    message,
    /** The person goes on elsewhere: what was said of the change before is
     * no longer said, but for what this very press turned down. */
    quiet: useCallback(() => {
      if (!stillSaid()) setMessage(null);
    }, [stillSaid]),
    onPanelEdit,
    onCommandEdit,
    onFieldEdit,
    undo,
    undoable,
    exitAdded,
    leaveHalf,
    applyTemplate: (template: Template) =>
      inLine(() => applyTemplate(template)),
    restorePrevious: (previous: PreviousWorkflow) =>
      inLine(() => restorePrevious(previous)),
    startOver: () => inLine(startOver),
  };
};
