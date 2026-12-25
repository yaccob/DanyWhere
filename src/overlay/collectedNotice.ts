// DanyWhere: what the overlay says after a shortcut of the collected
// context (`danywhere_core::context_keys`): the application and the length
// of a piece and how many there are, or why nothing was taken. Never a text
// or a window's title: the notice holds none.
import type { TFunction } from "i18next";
import type { CollectedNotice, NotTaken } from "@/bindings";

const REASON_KEYS: Record<NotTaken, string> = {
  nothing_selected: "overlay.collected.nothingSelected",
  not_given_away: "overlay.collected.notGivenAway",
  excluded_app: "overlay.collected.excludedApp",
  secret_field: "overlay.collected.secretField",
  own_app: "overlay.collected.ownApp",
  no_accessibility: "overlay.collected.noAccessibility",
  unavailable: "overlay.collected.unavailable",
  app_changed: "overlay.collected.appChanged",
  no_primary_selection: "overlay.collected.noPrimarySelection",
  marked_secret: "overlay.collected.markedSecret",
  already_added: "overlay.collected.alreadyAdded",
  runs_as_administrator: "overlay.collected.runsAsAdministrator",
  copy_first: "overlay.collected.copyFirst",
};

/** The notice's one sentence in `t`'s language; `language` writes the
 * numbers. */
export function collectedNoticeText(
  notice: CollectedNotice,
  t: TFunction,
  language: string,
): string {
  const number = (count: number) =>
    new Intl.NumberFormat(language).format(count);
  const pieces = (count: number) =>
    t("settings.collectedContext.pieces", { count, n: number(count) });
  const chars = (count: number) =>
    t("settings.collectedContext.characters", { count, n: number(count) });
  switch (notice.kind) {
    // Which of the two collections it went into: the text, put in with
    // the next dictation, or the context.
    case "added": {
      const toText = notice.role === "text";
      const values = {
        app: notice.app ?? "",
        chars: chars(notice.chars),
        pieces: pieces(notice.pieces),
      };
      if (notice.app)
        return t(
          toText
            ? "overlay.collected.addedToTextFrom"
            : "overlay.collected.addedToContextFrom",
          values,
        );
      return t(
        toText
          ? "overlay.collected.addedToText"
          : "overlay.collected.addedToContext",
        values,
      );
    }
    // The application gave nothing; the text came from the clipboard
    // (Windows), into one of the two collections.
    case "added_from_clipboard":
      return t(
        notice.role === "text"
          ? "overlay.collected.addedToTextFromClipboard"
          : "overlay.collected.addedToContextFromClipboard",
        { chars: chars(notice.chars), pieces: pieces(notice.pieces) },
      );
    // From which collection, and what is left in it.
    case "removed": {
      const which = notice.role === "text" ? "Text" : "Context";
      const last = notice.pieces === 0 ? "Last" : "";
      const values = {
        app: notice.app ?? "",
        chars: chars(notice.chars),
        pieces: pieces(notice.pieces),
      };
      return t(
        `overlay.collected.removed${last}From${which}${notice.app ? "App" : ""}`,
        values,
      );
    }
    case "removed_all":
      return t("overlay.collected.removedAll", {
        pieces: pieces(notice.pieces),
      });
    case "cleared":
      return t(
        notice.role === "text"
          ? "overlay.collected.clearedText"
          : "overlay.collected.clearedContext",
        { pieces: pieces(notice.pieces) },
      );
    case "role_empty":
      return t(
        notice.role === "text"
          ? "overlay.collected.textEmpty"
          : "overlay.collected.contextEmpty",
      );
    case "empty":
      return t("overlay.collected.empty");
    case "not_taken":
      return t(REASON_KEYS[notice.reason]);
    case "not_added":
      return t("overlay.collected.notAdded");
    case "not_removed":
      return t("overlay.collected.notRemoved");
    case "brought_back":
      return t("overlay.collected.broughtBack", {
        pieces: pieces(notice.pieces),
      });
    case "too_late":
      return t("overlay.collected.tooLate");
    case "not_brought_back":
      return t("overlay.collected.notBroughtBack");
    case "reading":
      return t("overlay.collected.reading");
  }
}
