import { keyChoiceRefusal, keyChoiceText } from "./keyChoice";
import { keyRefusal, parseKeyRef, type KeyRef } from "./startKeys";

export type Translate = (
  key: string,
  options?: Record<string, unknown>,
) => string;

/** What a start, hold, instruction or end shortcut the backend refers to
 * is called (a start shortcut's keys, the others' names), in the layer
 * `layer` names where it names one (`default` for the defaults, else a
 * profile's id); null when the caller doesn't know it. */
export type KeyRefLabel = (ref: KeyRef, layer?: string) => string | null;

/** The name of the layer a refusal names (`default` for the defaults,
 * else a profile's id); null when the caller doesn't know it. */
export type LayerName = (layer: string) => string | null;

/** A sentence with a name left out reads without the gap. */
const tidy = (text: string): string =>
  text
    .replace(/\s+/g, " ")
    .replace(/\s+([,.:;!?])/g, "$1")
    .trim();

/** How the notice names a start, hold, instruction or end shortcut: "Start
 * shortcut ⌃ Space", "Hold shortcut ⌃⇧ Space held", "Instruction shortcut
 * ⇥", "End shortcut Senden", or just its kind when its name isn't
 * known. */
const keyRefName = (
  ref: KeyRef,
  t: Translate,
  label?: KeyRefLabel,
  layer?: string,
): string => {
  const known = label?.(ref, layer) ?? "";
  return tidy(
    ref.kind === "start"
      ? t("settings.startKeys.refName", { shortcut: known })
      : t(`settings.${ref.kind}Keys.refName`, { name: known }),
  );
};

/**
 * DanyWhere: a refusal of the backend for a key combination, as a sentence:
 * the start, hold, instruction and end shortcuts' own codes (qa
 * 2026-11-26_1810, "Prüfung und Garantien", "Schnittstelle Phase 2"), a combination the service without Accessibility
 * can't take, or another shortcut that already has it ("conflict:<binding
 * id>"), by that shortcut's name; a start, hold, instruction or end
 * shortcut (`conflict:start_key:<id>` …) by its keys or name through
 * `label`. A conflict in a layer (`…@<layer>`, from a change of one of the
 * whole app's shortcuts) names that layer's shortcut and, through
 * `layerName`, the layer. `null` for any other refusal, whose reason the caller shows as it
 * came. One place for the shortcut fields, the four lists and the scoped
 * writes of a shortcut.
 */
export const shortcutRefusalText = (
  error: string,
  t: Translate,
  label?: KeyRefLabel,
  os = "",
  layerName?: LayerName,
): string | null => {
  // DanyWhere: keys that can't work on this computer (`key_choice`).
  const choice = keyChoiceRefusal(error);
  if (choice) return keyChoiceText(choice, t, os);
  const refusal = keyRefusal(error);
  if (refusal) {
    if (!refusal.ref) return t(refusal.key);
    return tidy(t(refusal.key, { shortcut: label?.(refusal.ref) ?? "" }));
  }
  if (error.includes("service-shortcut-invalid")) {
    return t("settings.general.insertService.invalid");
  }
  const conflict =
    /conflict:([a-z_]+)(?::([A-Za-z0-9_.-]+))?(?:@([A-Za-z0-9_.-]+))?/.exec(
      error,
    );
  if (conflict) {
    const layer = conflict[3];
    // A key of a workflow changed on the page (`conflict:workflow:<exit>`),
    // which has no name of its own: the workflow, and whose.
    if (conflict[1] === "workflow") {
      const profile = layer ? layerName?.(layer) : null;
      return profile
        ? t("settings.workflow.keyOfWorkflowIn", { profile })
        : t("settings.workflow.keyOfWorkflow");
    }
    const ref = conflict[2]
      ? parseKeyRef(`${conflict[1]}:${conflict[2]}`)
      : null;
    const name = ref
      ? keyRefName(ref, t, label, layer)
      : t(`settings.general.shortcut.bindings.${conflict[1]}.name`, {
          defaultValue: conflict[1],
        });
    const profile = layer ? layerName?.(layer) : null;
    return profile
      ? t("settings.general.insertService.conflictIn", { name, profile })
      : t("settings.general.insertService.conflict", { name });
  }
  return null;
};
