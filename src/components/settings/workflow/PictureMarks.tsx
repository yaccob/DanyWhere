import React from "react";
import type { Drawn, DrawnAt } from "@/lib/workflowDiagram/draw";
import { atOf, type Chosen } from "./followPicture";
import { warningPlaces } from "./withoutEnd";

/** How far each frame lies outside its box or circle, and how thick it is,
 * in the window's pixels whatever the picture's size: the chosen one's
 * solid, the last change's dashed, so the two differ in more than their
 * colour. A box has one frame only: the chosen one's goes first. */
const CHOSEN = { out: 3, width: 3 };
const CHANGED = { out: 3, width: 2.5, dash: "7 4" };
const PICKABLE = { out: 3, width: 2 };
/** Where the keyboard stands: thicker than the chosen one and than the frame of
 * a circle to choose, so it differs from both. */
const STANDS = { out: 4, width: 4 };

/** A frame around `at`: a box's rectangle or a circle, `out` further out. */
export const Shape: React.FC<
  { at: DrawnAt; round: boolean; out?: number } & React.SVGProps<
    SVGRectElement & SVGCircleElement
  >
> = ({ at, round, out = 0, ...rest }) =>
  round ? (
    <circle
      cx={at.x + at.width / 2}
      cy={at.y + at.height / 2}
      r={at.width / 2 + out}
      {...rest}
    />
  ) : (
    <rect
      x={at.x - out}
      y={at.y - out}
      width={at.width + 2 * out}
      height={at.height + 2 * out}
      {...rest}
    />
  );

interface Props {
  drawn: Drawn;
  scale: number;
  /** What a click takes: boxes and circles, only circles (a target is
   * being chosen), or nothing. */
  takes: "all" | "circles" | "none";
  chosen: Chosen | null;
  /** The boxes the last change changed, by their number. */
  changed: ReadonlySet<number>;
  /** Where the keyboard stands, in the picture or in the list below it. */
  stand?: Chosen | null;
  /** The circles the page warns of, by their ids: each has a warning
   * triangle (`withoutEnd.ts`). */
  warned?: ReadonlySet<number>;
}

const NONE: ReadonlySet<number> = new Set();

/** The triangle, in a square of 16. */
const TRIANGLE = "M8 1.5 15 14H1Z";
const laidAt = ({ x, y, width }: DrawnAt) =>
  `translate(${x} ${y}) scale(${width / 16})`;

/** The warning triangle at a circle, beside its number (`warningPlace`):
 * told by its shape and its exclamation mark, not by its colour alone. What
 * it says stands in the circle's field, in the list, above the diagram and in
 * the sentence of where the keyboard stands. */
const Warning: React.FC<{ id: number; at: DrawnAt }> = ({ id, at }) => {
  return (
    <g data-warned={id} transform={laidAt(at)}>
      <path
        d={TRIANGLE}
        className="fill-warning stroke-background"
        strokeWidth={1.4}
        strokeLinejoin="round"
        paintOrder="stroke"
      />
      <path
        d="M8 5.6v4.2M8 11.7v.4"
        className="stroke-background"
        fill="none"
        strokeWidth={1.7}
        strokeLinecap="round"
      />
    </g>
  );
};

/**
 * DanyWhere: what lies over the diagram and never in it: the places one can
 * click, which are never seen, a solid frame around the chosen box or circle,
 * a dashed one around each other box the last change changed, a warning
 * triangle at each circle no key leads out of with the text or back to rest,
 * and a frame around the part where the keyboard stands. What the pointer is
 * on gets none: it stays as it is while the rest recedes (`restAside.ts`).
 */
export const PictureMarks: React.FC<Props> = React.memo(
  ({ drawn, scale, takes, chosen, changed, stand = null, warned = NONE }) => {
    const line = (width: number) => ({
      fill: "none",
      strokeWidth: width,
      vectorEffect: "non-scaling-stroke" as const,
    });
    const hit =
      "pointer-events-auto cursor-pointer fill-transparent stroke-transparent group-active:cursor-grabbing";
    const all = [
      ...drawn.boxes.map((box) => ({
        round: false,
        at: box.at,
        mark: { "data-box": box.k },
        takes: takes === "all",
        chosen: chosen?.kind === "box" && chosen.k === box.k,
        changed: changed.has(box.k),
        id: box.k,
        key: `b${box.k}`,
      })),
      ...drawn.states.map((state) => ({
        round: true,
        at: state.at,
        mark: { "data-state": state.id },
        takes: takes !== "none",
        chosen: chosen?.kind === "circle" && chosen.id === state.id,
        changed: false,
        id: state.id,
        key: `s${state.id}`,
      })),
    ];
    const stands = atOf(drawn, stand);
    const places = warningPlaces(drawn, warned);
    return (
      <svg
        aria-hidden="true"
        data-testid="workflow-marks"
        viewBox={`0 0 ${drawn.width} ${drawn.height}`}
        className="pointer-events-none absolute"
        style={{ width: drawn.width * scale, height: drawn.height * scale }}
      >
        {all.map(
          ({ takes: takesIt, round, at, mark, key }) =>
            takesIt && (
              <Shape
                key={key}
                at={at}
                round={round}
                className={hit}
                strokeWidth={1.5}
                vectorEffect="non-scaling-stroke"
                {...mark}
              />
            ),
        )}
        {/* A click on a triangle is one on its circle, over whatever box or
            circle it reaches; as wide as it is seen, with its edge. */}
        {takes !== "none" &&
          [...places].map(([id, at]) => (
            <path
              key={`w${id}`}
              d={TRIANGLE}
              transform={laidAt(at)}
              className={hit}
              strokeWidth={1.4}
              data-state={id}
              data-warning=""
            />
          ))}
        <g className="pointer-events-none">
          {takes === "circles" &&
            all.map(
              ({ round, at, key }) =>
                round && (
                  <Shape
                    key={key}
                    at={at}
                    round
                    out={PICKABLE.out / scale}
                    data-pickable=""
                    className="stroke-logo-primary"
                    {...line(PICKABLE.width)}
                  />
                ),
            )}
          {all.map(
            ({ changed: changedIt, chosen: chosenIt, round, at, id, key }) =>
              changedIt &&
              !chosenIt && (
                <Shape
                  key={key}
                  at={at}
                  round={round}
                  out={CHANGED.out / scale}
                  data-changed=""
                  data-of={id}
                  className="stroke-plum"
                  {...line(CHANGED.width)}
                  strokeDasharray={CHANGED.dash}
                />
              ),
          )}
          {stands && (
            <Shape
              at={stands}
              round={stand?.kind === "circle"}
              out={STANDS.out / scale}
              data-stands=""
              className="stroke-logo-primary"
              {...line(STANDS.width)}
            />
          )}
          {all.map(
            ({ chosen: chosenIt, round, at, id, key }) =>
              chosenIt && (
                <Shape
                  key={key}
                  at={at}
                  round={round}
                  out={CHOSEN.out / scale}
                  data-chosen=""
                  data-of={id}
                  className="stroke-logo-primary"
                  {...line(CHOSEN.width)}
                />
              ),
          )}
          {/* Above the frames, which would cut it. */}
          {[...places].map(([id, at]) => (
            <Warning key={`w${id}`} id={id} at={at} />
          ))}
        </g>
      </svg>
    );
  },
);
PictureMarks.displayName = "PictureMarks";
