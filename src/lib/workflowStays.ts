// DanyWhere: a change that a workflow the person changed in the diagram can't
// take isn't made (`danywhere_core::workflow::stored::refusal`), and one of
// the defaults leaves a profile whose own workflow can't take it what it had.
// The sentences for both, in one place.
import i18n from "i18next";
import { storeLayerName } from "@/components/settings/end-keys/keyRefLabel";

/** The program's code for it, followed by the layers (`stored::STAYS`). */
const STAYS = "workflow-stays:";

const names = (layers: readonly string[]): string => {
  const nameOf = storeLayerName((key, options) => i18n.t(key, options));
  return new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(
    layers.map((layer) => nameOf(layer) ?? layer),
  );
};

/** Why nothing changed in `layers`, and where it is changed instead. */
export const staysText = (layers: readonly string[]) => ({
  title: i18n.t("settings.workflow.stays.title"),
  detail: i18n.t("settings.workflow.stays.detail", { layers: names(layers) }),
});

/** `staysText` of the program's refusal `error`; null for any other. */
export const staysRefusal = (error: string) =>
  error.startsWith(STAYS)
    ? staysText(error.slice(STAYS.length).split(":"))
    : null;

/** That `profiles` keep their shortcuts and their choice as their own. */
export const holdsText = (profiles: readonly string[]): string =>
  i18n.t("settings.workflow.stays.holds", { profiles: names(profiles) });
