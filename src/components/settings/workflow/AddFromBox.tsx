import React from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { onlyWaits } from "./circleFacts";
import { drawnName } from "./circleNames";
import { oneTapOf } from "./landing";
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

/**
 * DanyWhere: in the field at a box, the way to a new exit, which only the
 * field at a circle has (`CircleField`): it opens that one, ready to fill in.
 */
export const AddFromBox: React.FC<{
  drawn: Drawn;
  box: DrawnBox;
  onAdd: (circle: DrawnCircle) => void;
}> = ({ drawn, box, onAdd }) => {
  const { t } = useTranslation();
  const circle = goesOnFrom(drawn, box);
  if (!circle) return null;
  return (
    <Button
      variant="secondary"
      size="sm"
      className="flex items-center gap-1 text-start"
      onClick={() => onAdd(circle)}
    >
      <Plus className="size-3.5 shrink-0" aria-hidden="true" />
      {t("settings.workflow.edit.addFrom", {
        circle: drawnName(circle.number, drawn, t, "in"),
      })}
    </Button>
  );
};
