/**
 * DanyWhere: what is begun in a field of the page "Workflow" and not added
 * stays at its box or state (`newExitDrafts.ts`) when the field closes or
 * opens elsewhere: which closed fields hold something (`BegunField`), kept as
 * one goes and taken up again as one comes back, and what is said of what
 * went by itself: with its box or state, or as one left the page.
 */
import { useCallback, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import {
  draftsOf,
  keepDraft,
  useScopedDrafts,
} from "@/stores/scopedDraftStore";
import type { Opened } from "./BoxField";
import { drawnName } from "./circleNames";
import { boxOf, circleOf, isSame, type Chosen } from "./followPicture";
import { oneTapOf } from "./landing";
import { endDrafts, holdsBegun, isIdle, keepProposed } from "./newExitDrafts";
import type { Releasing } from "./StateExitField";
import { releaseForm } from "./stateExit";
import type { useDrawnWorkflow } from "./useDrawnWorkflow";
import { boxEvent } from "./wayWords";

type T = ReturnType<typeof useTranslation>["t"];

/** A closed field that holds something begun: where it was open, as which
 * opening, and what of it was opened. */
export interface BegunField {
  at: Chosen;
  opening: number;
  opened: Opened;
}

/** Under which name a place keeps, in words, what went as its page was left,
 * until the page has said so. */
const WENT = "workflow/went";

/** A box or a state by its name. */
export const partName = (
  at: Chosen,
  drawn: Drawn,
  os: OSType,
  t: T,
): string => {
  const box = boxOf(drawn, at);
  if (box)
    return t("settings.workflow.edit.boxIn", {
      event: boxEvent(drawn, box, os, t),
      circle: drawnName(
        oneTapOf(drawn, box)?.first.from ?? box.from,
        drawn,
        t,
        "in",
      ),
    });
  return drawnName(circleOf(drawn, at)?.number ?? 0, drawn, t);
};

/** Whether one field opens at both: at the same part, or at the two halves
 * of one tap. */
export const isOneField = (
  drawn: Drawn | null,
  a: Chosen | null,
  b: Chosen | null,
): boolean => {
  if (isSame(a, b)) return true;
  const [one, other] = [boxOf(drawn, a), boxOf(drawn, b)];
  const tap = drawn && one && oneTapOf(drawn, one);
  return !!tap && !!other && (tap.first === other || tap.release === other);
};

/** The field as it is open now. */
interface OpenField {
  opening: number;
  opened: Opened;
  /** The release it was opened to add, with what was chosen for it before. */
  releasing: Releasing | null;
}

interface Asked {
  place: string;
  os: OSType;
  drawn: Drawn | null;
  editing: WorkflowEditing | null;
  picture: Pick<
    ReturnType<typeof useDrawnWorkflow>,
    "chosen" | "begunFields" | "setBegunFields" | "begunFieldsNow" | "lost"
  >;
  open: OpenField;
  /** Says that what was begun at these is gone. */
  sayWent: (what: string[]) => void;
}

export const useBegunFields = ({
  place,
  os,
  drawn,
  editing,
  picture: { chosen, begunFields, setBegunFields, begunFieldsNow, lost },
  open,
  sayWent,
}: Asked) => {
  const { t } = useTranslation();
  /** As drawn last, for what comes between two drawings. */
  const now = useRef({ chosen, drawn, editing, open });
  now.current = { chosen, drawn, editing, open };
  /** The last box or state a field was open at, which may be gone by the time
   * its name is asked for. */
  const name = useRef("");
  if (chosen && drawn && (boxOf(drawn, chosen) ?? circleOf(drawn, chosen)))
    name.current = partName(chosen, drawn, os, t);
  const tell = useRef(sayWent);
  tell.current = sayWent;

  /** The field closes: what is begun in it stays at its part. True where
   * something was. */
  const keep = useCallback((): boolean => {
    const { chosen, drawn, editing, open } = now.current;
    if (!chosen) return false;
    const { opening, opened, releasing } = open;
    const circle = circleOf(drawn, chosen);
    if (releasing?.does && circle && editing)
      keepProposed(
        place,
        opening,
        isIdle(editing, circle) ? "state" : "key",
        releaseForm(releasing),
      );
    if (!holdsBegun(place, opening)) return false;
    setBegunFields([
      ...begunFieldsNow.current.filter((one) => one.opening !== opening),
      { at: chosen, opening, opened },
    ]);
    return true;
  }, [place, setBegunFields, begunFieldsNow]);

  /** The release the field was opened for is cancelled or added: nothing of
   * it stays. */
  const releaseOver = useCallback(() => {
    now.current.open = { ...now.current.open, releasing: null };
  }, []);

  /** The field opens at `at`: what was begun there is open again. */
  const takeUp = useCallback(
    (at: Chosen): BegunField | null => {
      const { drawn } = now.current;
      const kept = begunFieldsNow.current;
      const found = kept.find((one) => isOneField(drawn, one.at, at));
      if (!found) return null;
      setBegunFields(kept.filter((one) => one !== found));
      return holdsBegun(place, found.opening) ? found : null;
    },
    [place, setBegunFields, begunFieldsNow],
  );

  // Leaving the page or its layer ends all of it: the numbers and ids the
  // forms name may be others by the time one is back. The page says so then.
  useEffect(() => {
    const went = draftsOf(place)[WENT];
    if (went) {
      keepDraft(place, WENT, null);
      tell.current(went.value as string[]);
    }
    return () => {
      const { drawn, open } = now.current;
      const names = begunFieldsNow.current.flatMap(({ at, opening }) =>
        drawn && holdsBegun(place, opening) ? [partName(at, drawn, os, t)] : [],
      );
      if (
        holdsBegun(place, open.opening) &&
        begunFieldsNow.current.every(({ opening }) => opening !== open.opening)
      )
        names.push(name.current);
      for (const { opening } of begunFieldsNow.current)
        endDrafts(place, opening);
      endDrafts(place, open.opening);
      setBegunFields([]);
      if (names.length > 0)
        keepDraft(place, WENT, { value: names, unsaved: false });
    };
    // Not again in another language.
  }, [place]);

  // One whose box or state is gone, closed or open.
  useEffect(() => {
    if (lost.length > 0) tell.current(lost);
  }, [lost]);
  /** The field opened as `opening` is gone: what is begun in it went along,
   * unless it was kept (`keep`). */
  const isGone = useCallback(
    (opening: number) => {
      if (begunFieldsNow.current.some((one) => one.opening === opening)) return;
      const held = holdsBegun(place, opening);
      endDrafts(place, opening);
      if (held) tell.current([name.current]);
    },
    [place, begunFieldsNow],
  );

  const drafts = useScopedDrafts((state) => state.drafts[place]);
  /** Of the closed fields those that hold something, in the order they were
   * left. */
  const waiting = useMemo(
    () => begunFields.filter(({ opening }) => holdsBegun(place, opening)),
    [begunFields, drafts, place],
  );
  return { waiting, keep, takeUp, releaseOver, isGone };
};

/** Whether the form for a new key is what waits in the field opened as
 * `opening`. */
export const waitsForKey = (place: string, opening: number): boolean =>
  holdsBegun(place, opening, ["state", "key"]);
