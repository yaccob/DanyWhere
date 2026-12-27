import React, { useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { drawnName } from "./circleNames";
import { WarningSign } from "./WarningSign";
import type { Chosen } from "./followPicture";

/**
 * DanyWhere: the picture's content as a table one can read with a screen
 * reader, in the picture's numbers: for each circle each box, its key,
 * what happens and where it leads; where the workflow can be changed, a
 * button per box and one per circle open the field at it, the keyboard's
 * way to what a click on the picture opens.
 */
export const WorkflowList: React.FC<{
  drawn: Drawn;
  /** What is said of a circle beside its boxes: that no key ends a recording
   * there with its text; null for nothing. */
  warning?: (circle: DrawnCircle) => string | null;
  /** Opens the field at a box or a circle, `from` the button that takes the
   * focus again; none where nothing can be changed. */
  onChoose?: (chosen: Chosen, from: HTMLElement) => void;
  /** The box or circle whose button has the focus, null once none has. */
  onFocused?: (focused: Chosen | null) => void;
}> = ({ drawn, warning, onChoose, onFocused }) => {
  const { t } = useTranslation();
  const table = useRef<HTMLTableElement>(null);
  const tell = (at: Element | null) => {
    const part = at instanceof HTMLElement ? at.dataset.opens : undefined;
    const [kind, number] = part?.split(" ") ?? [];
    if (kind === "box") onFocused?.({ kind, k: Number(number) });
    else if (kind === "circle") onFocused?.({ kind, id: Number(number) });
    else onFocused?.(null);
  };
  // In a picture drawn anew the button that keeps the focus may stand for
  // another box, or be gone without a word.
  useLayoutEffect(() => {
    const at = document.activeElement;
    tell(table.current?.contains(at) ? at : null);
  }, [drawn, onChoose === undefined]);
  const warningAt = (number: number) => {
    const circle = drawn.states.find((state) => state.number === number);
    return circle ? (warning?.(circle) ?? null) : null;
  };
  // A circle nothing leaves has no row of its own to say it in.
  const left = new Set(drawn.boxes.map((box) => box.from));
  const ends = drawn.states
    .filter((state) => !left.has(state.number))
    .map((state) => ({ state, says: warningAt(state.number) }))
    .filter(({ says }) => says !== null);
  return (
    <details className="text-sm">
      <summary className="cursor-pointer text-ink-2">
        {t("settings.workflow.list.title")}
      </summary>
      <table
        ref={table}
        className="mt-2 w-full text-start"
        data-testid="workflow-list"
        onFocus={(event) => tell(event.target)}
        onBlur={() => tell(null)}
      >
        <caption className="sr-only">
          {t("settings.workflow.list.caption")}
        </caption>
        <thead>
          <tr className="text-ink-3 text-xs">
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.circle")}
            </th>
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.key")}
            </th>
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.does")}
            </th>
            <th scope="col" className="text-start">
              {t("settings.workflow.list.to")}
            </th>
            {onChoose && (
              <th scope="col" className="sr-only">
                {t("settings.workflow.edit.change")}
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {drawn.boxes.map((box, i) => (
            <tr key={i} className="border-t border-line align-top">
              <th scope="row" className="text-start font-normal pe-3">
                {box.from === 0
                  ? t("settings.workflow.list.rest")
                  : drawnName(box.from, drawn, t)}
                {drawn.boxes[i - 1]?.from !== box.from &&
                  warningAt(box.from) && (
                    <span className="block text-ink-2">
                      <WarningSign /> {warningAt(box.from)}
                    </span>
                  )}
                {onChoose && drawn.boxes[i - 1]?.from !== box.from && (
                  <button
                    type="button"
                    data-opens={`circle ${drawn.states.find((state) => state.number === box.from)?.id}`}
                    className="block underline text-logo-primary"
                    aria-label={t("settings.workflow.edit.addFrom", {
                      circle: drawnName(box.from, drawn, t),
                    })}
                    onClick={(event) => {
                      const circle = drawn.states.find(
                        (state) => state.number === box.from,
                      );
                      if (circle)
                        onChoose(
                          { kind: "circle", id: circle.id },
                          event.currentTarget,
                        );
                    }}
                  >
                    {t("settings.workflow.edit.add")}
                  </button>
                )}
              </th>
              <td className="pe-3">
                {box.event}
                {box.muted && (
                  <span className="text-ink-3">
                    {" "}
                    {t("settings.workflow.list.notHere")}
                  </span>
                )}
              </td>
              <td className="pe-3">
                {box.text || t("settings.workflow.list.nothing")}
              </td>
              <td>
                {box.to === null
                  ? t("settings.workflow.list.toRest")
                  : drawnName(box.to, drawn, t)}
              </td>
              {onChoose && (
                <td className="ps-2">
                  <button
                    type="button"
                    data-opens={`box ${box.k}`}
                    className="underline text-logo-primary"
                    aria-label={t("settings.workflow.edit.changeBox", {
                      event: box.event,
                      circle:
                        box.from === 0
                          ? t("settings.workflow.list.rest")
                          : drawnName(box.from, drawn, t),
                    })}
                    onClick={(event) =>
                      onChoose({ kind: "box", k: box.k }, event.currentTarget)
                    }
                  >
                    {t("settings.workflow.edit.change")}
                  </button>
                </td>
              )}
            </tr>
          ))}
          {ends.map(({ state, says }) => (
            <tr key={`end ${state.id}`} className="border-t border-line">
              <th
                scope="row"
                colSpan={onChoose ? 5 : 4}
                className="text-start font-normal"
              >
                {drawnName(state.number, drawn, t)}
                <span className="block text-ink-2">
                  <WarningSign /> {says}
                </span>
              </th>
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
};
