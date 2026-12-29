import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { onlyWaits } from "./circleFacts";
import { drawnName } from "./circleNames";
import { oneTapOf, releaseOf, tapsOf } from "./landing";
import { circleNumbered } from "./pictureWalk";

/** The circle a person at `box` goes on from: the one it leads to. A box that
 * leads back to rest ends its way, so there it is the one it leaves, in which
 * one stands beside it, also where the release of its key comes before rest;
 * so it is for a key going up that is no exit. */
export const goesOnFrom = (
  drawn: Drawn,
  box: DrawnBox,
): DrawnCircle | undefined => {
  // Beside a tap one is where its key is up.
  const tap = oneTapOf(drawn, box);
  if (tap) {
    const { to, first } = tap;
    const ends =
      !to || onlyWaits(drawn.boxes, to, (one) => one.actions.length > 0);
    return circleNumbered(drawn, ends ? first.from : to);
  }
  const ends =
    !box.to || onlyWaits(drawn.boxes, box.to, (one) => one.actions.length > 0);
  return circleNumbered(
    drawn,
    !ends && box.exits.length > 0 ? box.to : box.from,
  );
};

/** The two states a key can be added in after `box`, whose key goes down there
 * and up again further on: where it was let go of, and where it is still down,
 * also where nothing happens as it is let go of; null where there is one place
 * only. */
const bothPlaces = (
  drawn: Drawn,
  box: DrawnBox,
): {
  after: DrawnCircle;
  whileDown: DrawnCircle;
  tapped: boolean;
  /** One stands in `after` before the key is pressed, not after its release. */
  ends: boolean;
} | null => {
  const tap = oneTapOf(drawn, box) ?? tapsOf(drawn, box)[0] ?? null;
  const down = tap?.first ?? box;
  const waits = (circle: number) =>
    onlyWaits(drawn.boxes, circle, (one) => one.actions.length > 0);
  if (!down.to) return null;
  const up = releaseOf(drawn.boxes, down, ({ key }) => key);
  if (!up || up.to === down.to) return null;
  // One that leads back to rest ends its way: one stands where it began.
  const ends = waits(down.to);
  if (ends && down.on !== "press") return null;
  const after = ends
    ? circleNumbered(drawn, down.from)
    : circleNumbered(drawn, up.to && !waits(up.to) ? up.to : 0);
  const whileDown = circleNumbered(drawn, down.to);
  return after && whileDown
    ? { after, whileDown, tapped: tap !== null, ends }
    : null;
};

/**
 * DanyWhere: in the field at a box, the way to a new exit, which only the
 * field at a circle has (`CircleField`): it opens that one, ready to fill in.
 * A key that is still down where its box leads has two such places, and the
 * one after its release comes first (user, 2026-12-28: the one button led to
 * the state that is there only while the key is held, and the next was meant).
 * The state in between two halves of a tap has no number here, as in its form.
 */
export const AddFromBox: React.FC<{
  drawn: Drawn;
  box: DrawnBox;
  onAdd: (circle: DrawnCircle) => void;
}> = ({ drawn, box, onAdd }) => {
  const { t } = useTranslation();
  const lead = useId();
  const E = "settings.workflow.edit";
  const add = (circle: DrawnCircle, text: string) => (
    <Button
      variant="secondary"
      size="sm"
      className="flex max-w-full items-center gap-1 text-start"
      onClick={() => onAdd(circle)}
    >
      <Plus className="size-3.5 shrink-0" aria-hidden="true" />
      {text}
    </Button>
  );
  const named = ({ number }: DrawnCircle) => ({
    circle: drawnName(number, drawn, t),
  });
  const both = bothPlaces(drawn, box);
  if (both) {
    const { after, whileDown, tapped, ends } = both;
    return (
      <div role="group" aria-labelledby={lead} className="space-y-1">
        <p id={lead}>{t(`${E}.addAnother`)}</p>
        <div className="flex flex-wrap gap-2">
          {add(
            after,
            ends ? named(after).circle : t(`${E}.afterRelease`, named(after)),
          )}
          {add(
            whileDown,
            tapped
              ? t(`${E}.whileDownOnly`)
              : t(`${E}.whileDown`, named(whileDown)),
          )}
        </div>
      </div>
    );
  }
  const circle = goesOnFrom(drawn, box);
  if (!circle) return null;
  return add(
    circle,
    t(`${E}.addFrom`, { circle: drawnName(circle.number, drawn, t, "in") }),
  );
};
