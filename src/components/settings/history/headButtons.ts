// DanyWhere: which of the buttons in History's head show their text beside
// their icon. A text that doesn't fit isn't broken into lines nor cut off:
// its button shows the icon alone, whose name is said when one points at it
// and to a screen reader.

/** The order in which the buttons give up their texts: the folder's first,
 * the longest and the least used, the settings' last, the one way there that
 * is in sight. */
export const GIVES_WAY = [
  "folder",
  "clear",
  "transcribe",
  "editor",
  "settings",
] as const;
export type HeadButton = (typeof GIVES_WAY)[number];

export type TextsShown = Record<HeadButton, boolean>;

/** A text comes back only where this many pixels are left over. A text that
 * isn't shown is measured to the pixel only, so without them a head that
 * just fits could change to and fro without an end. */
export const SPARE = 4;

/** The buttons that show their texts in a head `room` pixels wide. `rest`:
 * what stands there whatever is shown, the title, the choice of the view and
 * the buttons with their icons alone; `texts`: what each button's text adds
 * to it; `was`: the buttons that show theirs now. */
export const textsShown = (
  room: number,
  rest: number,
  texts: Record<HeadButton, number>,
  was: TextsShown,
): TextsShown => {
  const fitting = (space: number): TextsShown => {
    const shown = {
      folder: true,
      clear: true,
      transcribe: true,
      editor: true,
      settings: true,
    };
    let width = rest + GIVES_WAY.reduce((sum, name) => sum + texts[name], 0);
    for (const name of GIVES_WAY) {
      if (width <= space) break;
      shown[name] = false;
      width -= texts[name];
    }
    return shown;
  };
  const now = fitting(room);
  const comesBack = GIVES_WAY.some((name) => now[name] && !was[name]);
  return comesBack ? fitting(room - SPARE) : now;
};
