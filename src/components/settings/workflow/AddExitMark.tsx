import React from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { AROUND_PLUS, plusPlace } from "./addPlace";
import type { Meant } from "./belongingLines";
import { drawnName } from "./circleNames";
import { circleOf, type Chosen } from "./followPicture";
import { warningPlaces } from "./withoutEnd";

/** An event that is the "+"'s own: the picture under it is not dragged, the
 * focus stays where it is, and the circle one came from stays the one pointed
 * at until the press is over. */
const own = (event: React.SyntheticEvent) => event.stopPropagation();

/**
 * DanyWhere: the "+" at a circle, which opens the field there to add an exit
 * (user, 2026-12-27: "ich finde hier keine Möglichkeit, aus dem Zustand 1
 * eine neue Taste zu definieren"): at the circle under the pointer, at the
 * chosen one and at the one the keyboard stands on. It lies over the picture
 * and moves nothing in it, and where nothing can be added there is none. A
 * button for the mouse and a screen reader; the keyboard, which stays in the
 * picture, has N for it (`usePictureKeys`).
 */
export const AddExitMark: React.FC<{
  drawn: Drawn;
  scale: number;
  /** The picture's corner, from the lower left corner of all it lies in. */
  from: { left: number; up: number };
  takes: "all" | "circles" | "none";
  /** The parts at which it is shown, where they are circles. */
  at: (Meant | null)[];
  /** The circles with a warning triangle, by their ids. */
  warned?: ReadonlySet<number>;
  onAdd?: (circle: Chosen) => void;
}> = ({ drawn, scale, from, takes, at, warned, onAdd }) => {
  const { t } = useTranslation();
  if (takes !== "all" || !onAdd) return null;
  const circles = new Set(
    at.flatMap((part) =>
      part?.kind === "circle" ? (circleOf(drawn, part) ?? []) : [],
    ),
  );
  if (circles.size === 0) return null;
  const marks = warned ? [...warningPlaces(drawn, warned).values()] : [];
  return (
    <div className="relative h-0 w-0">
      {[...circles].map((circle) => {
        const { x, y, r } = plusPlace(drawn, circle, scale, marks);
        const label = t("settings.workflow.edit.addFrom", {
          circle: drawnName(circle.number, drawn, t, "from"),
        });
        const reach = r + AROUND_PLUS;
        return (
          <button
            key={circle.id}
            type="button"
            tabIndex={-1}
            aria-label={label}
            aria-keyshortcuts="N"
            title={`${label} (N)`}
            data-add-exit={circle.id}
            className="group/plus absolute z-10 cursor-pointer rounded-full focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
            style={{
              left: from.left + x - reach,
              top: y - from.up - reach,
              width: 2 * reach,
              height: 2 * reach,
              padding: AROUND_PLUS,
            }}
            onPointerDown={own}
            onPointerOver={own}
            onPointerMove={own}
            onPointerUp={own}
            onMouseDown={(event) => {
              own(event);
              event.preventDefault();
            }}
            // A screen reader may put the focus here: the key is the button's.
            onKeyDown={(event) => {
              if (event.key === "Enter" || event.key === " ") own(event);
            }}
            onClick={() => onAdd({ kind: "circle", id: circle.id })}
          >
            <span className="flex size-full items-center justify-center rounded-full bg-background-ui text-on-accent ring-1 ring-background group-hover/plus:ring-2 group-hover/plus:ring-logo-primary">
              <Plus className="size-3/4" strokeWidth={3} aria-hidden="true" />
            </span>
          </button>
        );
      })}
    </div>
  );
};
