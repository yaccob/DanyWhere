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
  already_added: "overlay.collected.alreadyAdded",
};

/** The notice's one line in `t`'s language; `language` writes the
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
    case "added":
      return notice.app
        ? t("overlay.collected.addedFrom", {
            app: notice.app,
            chars: chars(notice.chars),
            pieces: pieces(notice.pieces),
          })
        : t("overlay.collected.added", {
            chars: chars(notice.chars),
            pieces: pieces(notice.pieces),
          });
    case "removed": {
      const last = notice.pieces === 0;
      const values = {
        app: notice.app ?? "",
        chars: chars(notice.chars),
        pieces: pieces(notice.pieces),
      };
      if (notice.app)
        return t(
          last
            ? "overlay.collected.removedLastFrom"
            : "overlay.collected.removedFrom",
          values,
        );
      return t(
        last ? "overlay.collected.removedLast" : "overlay.collected.removed",
        values,
      );
    }
    case "removed_all":
      return t("overlay.collected.removedAll", {
        pieces: pieces(notice.pieces),
      });
    case "empty":
      return t("overlay.collected.empty");
    case "not_taken":
      return t(REASON_KEYS[notice.reason]);
    case "not_added":
      return t("overlay.collected.notAdded");
    case "not_removed":
      return t("overlay.collected.notRemoved");
    case "reading":
      return t("overlay.collected.reading");
  }
}
