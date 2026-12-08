import type { TFunction } from "i18next";
import { BookA, Languages, Radio as LiveIcon } from "lucide-react";

/**
 * What a model can do besides transcribe: its icon, and its flag on a table
 * model and in the catalog's `capabilities`. Words under `modelTable.tags`.
 */
export const CAPABILITIES = {
  preview: { Icon: LiveIcon, flag: "streaming" },
  translate: { Icon: Languages, flag: "translate" },
  // DanyWhere: takes the word lists as vocabulary while it transcribes.
  wordLists: { Icon: BookA, flag: "vocabulary" },
} as const;

export type Capability = keyof typeof CAPABILITIES;

export const CAPABILITY_KEYS = Object.keys(CAPABILITIES) as Capability[];

/** DanyWhere: what a mark's tooltip says under its name. The "Live preview"
 * mark also says where the overlay is set while the preview has none to
 * show its words in (`lacksOverlay`, `lib/models/livePreviewOverlay.ts`). */
export const capabilityLine = (
  key: Capability,
  t: TFunction,
  lacksOverlay: boolean,
): string =>
  key === "preview" && lacksOverlay
    ? t("modelTable.tags.previewTitleNoOverlay", {
        page: t("sidebar.advanced"),
        group: t("settings.advanced.groups.output"),
        setting: t("settings.advanced.overlay.style.title"),
      })
    : t(`modelTable.tags.${key}Title`);
