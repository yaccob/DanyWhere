// DanyWhere: a text with some of its parts highlighted, such as what a
// search found in it (`components/ui/Highlighted.tsx`).

/** `text` cut into the parts to show plain and highlighted. */
export const splitHighlights = (
  text: string,
  ranges: [number, number][],
): { text: string; mark: boolean }[] => {
  const parts: { text: string; mark: boolean }[] = [];
  let at = 0;
  for (const [start, end] of ranges) {
    if (start > at) parts.push({ text: text.slice(at, start), mark: false });
    parts.push({ text: text.slice(start, end), mark: true });
    at = end;
  }
  if (at < text.length || parts.length === 0) {
    parts.push({ text: text.slice(at), mark: false });
  }
  return parts;
};
