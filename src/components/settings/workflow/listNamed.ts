import type { T } from "@/lib/workflowDiagram/fromView";

/** `names` in one list, `most` entries at most: what is more is counted in the
 * last of them, and never one alone, which is named instead. */
export const listNamed = (
  names: readonly string[],
  t: T,
  language: string,
  most = 5,
): string =>
  new Intl.ListFormat(language, { type: "conjunction" }).format(
    names.length > most
      ? [
          ...names.slice(0, most - 1),
          t("settings.workflow.box.sharedMore", {
            n: names.length - most + 1,
          }),
        ]
      : names,
  );
