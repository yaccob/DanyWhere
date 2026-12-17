import type { TFunction } from "i18next";
import { formatKeyCombination, type OSType } from "./utils/keyboard";

// DanyWhere: what the notice says when a spoken instruction alone, nothing
// dictated, came to nothing (the user, 2026-12-16). The detail Rust sends
// (`dictation_flow::nothing_back`) is JSON: `{"reason":"pieces-gave-nothing"}`
// when collected pieces went along and the answer was empty,
// `{"reason":"pieces-no-usable-text"}` when it was turned down,
// `{"reason":"not-post-processed"}` when text pieces were there but the
// profile it ended with never post-processes, so nothing went in, or
// `{"reason":"nothing-to-work-on","key":"<combination>","can_add":true}`
// when neither a dictation nor pieces did, with the combination "Add to
// Text" has in the dictation's settings ("" without one) and whether a
// piece can be added on this system at all (`can_add`: a selection can be
// read on request there; missing in an earlier build's detail). A dictation no longer looks
// at what is selected; a piece is the way a text goes along.

/** What the detail of the notice says. */
export type NothingBack =
  | { reason: "pieces-gave-nothing" }
  | { reason: "pieces-no-usable-text" }
  | { reason: "not-post-processed" }
  | { reason: "nothing-to-work-on"; key: string; canAdd: boolean };

/** The detail Rust sent, or `null` for one this build can't read. */
export const nothingBackOf = (detail?: string | null): NothingBack | null => {
  if (!detail) return null;
  try {
    const parsed: unknown = JSON.parse(detail);
    if (typeof parsed !== "object" || parsed === null) return null;
    const {
      reason,
      key,
      can_add: canAdd,
    } = parsed as { reason?: unknown; key?: unknown; can_add?: unknown };
    if (
      reason === "pieces-gave-nothing" ||
      reason === "pieces-no-usable-text" ||
      reason === "not-post-processed"
    )
      return { reason };
    if (reason === "nothing-to-work-on") {
      return {
        reason,
        key: typeof key === "string" ? key : "",
        canAdd: canAdd === true,
      };
    }
    return null;
  } catch {
    return null;
  }
};

/**
 * The notice's sentences for `detail` on the system `os`: what came to
 * nothing and, where nothing went along, how a text gets there, by the key
 * "Add to Text" has (written as `os` writes keys). Only where the detail
 * says a piece can be added here (`can_add`: the system reads a selection
 * on request, `SystemFacts::reads_selection` in the core); elsewhere the
 * notice says only that there was nothing to work on.
 */
export const instructionGaveNoText = (
  t: TFunction,
  detail: string | null | undefined,
  os: string,
): string => {
  const said = nothingBackOf(detail);
  if (said?.reason === "pieces-gave-nothing") {
    return t("errors.instructionGaveNoTextPieces");
  }
  if (said?.reason === "pieces-no-usable-text") {
    return t("errors.postProcessFailure.implausibleReply");
  }
  if (said?.reason === "not-post-processed") {
    return t("errors.instructionGaveNoTextNotPostProcessed");
  }
  const nothing = t("errors.instructionGaveNoTextNothing");
  if (said === null || !said.canAdd) return nothing;
  const action = t(
    "settings.general.shortcut.bindings.add_collected_text.name",
  );
  const howTo = said.key
    ? t("errors.instructionGaveNoTextAddPiece", {
        key: formatKeyCombination(said.key, os as OSType, t),
        action,
      })
    : t("errors.instructionGaveNoTextAddPieceNoKey", { action });
  return `${nothing} ${howTo}`;
};
