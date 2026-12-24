import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { samePart, type Meant } from "./belongingLines";

interface Place {
  clientX: number;
  clientY: number;
}

interface Asked {
  /** What of the picture lies at a place of the window. */
  partThere: (at: Place) => Meant | null;
  /** The picture is being dragged and goes along with the pointer. */
  dragging: () => boolean;
  /** The part the keyboard is at in the list below the picture. */
  focused: Meant | null;
  /** The picture and its size and place: another one lies otherwise under
   * the pointer. */
  drawn: unknown;
  view: unknown;
}

/**
 * DanyWhere: the part of the diagram the pointer means. One that only rests
 * while the keyboard goes on means none until it moves or presses: the
 * picture moves under it, or the page scrolls the picture under one that
 * lies beside it, and the browser says each time that the pointer came.
 */
export const usePointedPart = ({
  partThere,
  dragging,
  focused,
  drawn,
  view,
}: Asked) => {
  /** Where the pointer is in the window while over the picture, and whether
   * it only `rests` there. */
  const pointer = useRef<(Place & { rests?: boolean }) | null>(null);
  /** Where in the window it was last, over the picture or not. */
  const last = useRef<(Place & { rests: boolean }) | null>(null);
  const [pointed, setPointed] = useState<Meant | null>(null);
  /** The last thing pressed was a key for the picture: what lies under the
   * pointer isn't lit until it moves. */
  const [byKeys, setByKeys] = useState(false);

  /** Finds the part under the pointer again: the pointer moved, or the
   * picture did under it. */
  const point = () => {
    if (dragging()) return;
    const on = pointer.current;
    const next = on && !on.rests ? partThere(on) : null;
    setPointed((was) => (samePart(was, next) ? was : next));
  };
  const rest = () => {
    if (pointer.current) pointer.current.rests = true;
    if (last.current) last.current.rests = true;
  };
  useLayoutEffect(() => {
    if (focused) rest();
  }, [focused]);
  // A new picture, this one at another size or place, or the keyboard's turn.
  useLayoutEffect(point, [drawn, view, focused]);

  // Heard before the picture's own handlers, which ask for it.
  useEffect(() => {
    const note = ({ type, clientX, clientY }: PointerEvent) => {
      const was = last.current;
      const stays =
        type !== "pointerdown" &&
        was?.clientX === clientX &&
        was.clientY === clientY;
      if (!stays) last.current = { clientX, clientY, rests: false };
    };
    const heard = ["pointermove", "pointerover", "pointerdown"] as const;
    for (const type of heard) window.addEventListener(type, note, true);
    return () => {
      for (const type of heard) window.removeEventListener(type, note, true);
    };
  }, []);
  // A window that is closed is only hidden, and no pointer leaves it then.
  useEffect(() => {
    const forget = () => {
      pointer.current = null;
      setPointed(null);
    };
    window.addEventListener("blur", forget);
    return () => window.removeEventListener("blur", forget);
  }, []);

  return {
    pointed,
    byKeys,
    point,
    /** The pointer moved over the picture, or a part of it came under one
     * that rests: a page that scrolled moves it too. */
    pointAt: (event: React.PointerEvent) => {
      // A finger isn't over anything before it presses.
      if (event.pointerType === "touch") return;
      const { clientX, clientY } = event;
      const was = pointer.current;
      if (was?.clientX !== clientX || was.clientY !== clientY) {
        const rests = last.current?.rests ?? false;
        pointer.current = { clientX, clientY, rests };
        if (!rests) setByKeys(false);
      }
      point();
    },
    pointerPresses: () => {
      if (pointer.current) pointer.current.rests = false;
    },
    pointerLeaves: () => {
      pointer.current = null;
      if (!last.current?.rests) setByKeys(false);
      point();
    },
    /** A key was pressed for the picture. */
    keysTakeOver: () => {
      rest();
      setByKeys(true);
      setPointed(null);
    },
  };
};
