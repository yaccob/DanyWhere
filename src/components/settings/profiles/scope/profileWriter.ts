// DanyWhere: writing a value where the page says (qa 2026-11-19_1711 P7,
// P7.3, P10): into the defaults or one profile, through the commands of the
// coupling model (`profile_layers.rs`), never by the old rule "where the
// value in use came from". One place for every write of the scoped pages:
// `useSettings` goes through it, and so do the few components that called
// a command of their own (word lists, effort, end shortcuts).
import i18n from "i18next";
import {
  commands,
  type AppSettings,
  type JsonValue,
  type PlannedChange,
  type ResetRefused,
} from "@/bindings";
import { useSettingsStore } from "@/stores/settingsStore";
import { notify } from "@/stores/noticeStore";
import { promptOrdersCoupled } from "@/stores/promptOrderCoupling";
import { guardWorkflows, makesWorkflow } from "@/stores/workflowGuardStore";
import { saving } from "@/lib/fieldSaves";
import { inTurn } from "@/lib/inTurn";
import { shortcutRefusalText } from "@/lib/shortcutRefusal";
import { staysRefusal } from "@/lib/workflowStays";
import { storeKeyRefLabel, storeLayerName } from "../../end-keys/keyRefLabel";
import {
  becomesOwn,
  patchScope,
  placeOfScope,
  scopeValues,
  type LayeredProfile,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { kindOf } from "./fieldKinds";
import { useDecoupleBar } from "./decoupleBarStore";
import { resetRefusalText } from "./resetRefusal";
import { useSettingsScope } from "./SettingsScope";

type Outcome =
  | { status: "ok"; data: unknown }
  | { status: "error"; error: string };

const layered = (): LayeredSettings =>
  (useSettingsStore.getState().settings ?? {}) as unknown as LayeredSettings;

const profileOf = (scope: Scope): LayeredProfile | null =>
  scope.kind === "profile"
    ? (layered().profiles?.find((profile) => profile.id === scope.id) ?? null)
    : null;

/** Where a value of `scope` is stored, as one name. */
const placeOf = (scope: Scope, ...path: string[]) =>
  [placeOfScope(scope), ...path].join("/");

/** A value as the commands take it: plain JSON. */
const json = (value: unknown): JsonValue =>
  (value === undefined ? null : value) as JsonValue;

/**
 * Runs `command`, tells a failure and refreshes the settings. In a profile,
 * a value that was coupled before becomes its own: the bar of P7.3 offers
 * to change the default instead.
 */
/** Turns a refusal of the backend into the notice's title; the default is
 * "Couldn't save the change" with the backend's reason. */
export type Describe = (error: string) => string | null;

const writeNow = async (
  scope: Scope,
  field: string,
  entry: string | undefined,
  command: () => Promise<Outcome>,
  describe?: Describe,
  answered?: (stored: boolean) => void,
): Promise<boolean> => {
  const store = useSettingsStore.getState();
  const profile = profileOf(scope);
  const decouples =
    profile !== null && becomesOwn(profile, field, kindOf(field), entry);
  const updateKey = entry === undefined ? field : `${field}:${entry}`;
  store.setUpdating(updateKey, true);
  let stored = false;
  try {
    const result = await command();
    if (result.status === "error") {
      const stays = staysRefusal(result.error);
      const title = stays?.title ?? describe?.(result.error);
      notify({
        cause: title ? "person" : { app: "SettingsNotChanged" },
        title: title ?? i18n.t("settings.profileView.errors.save"),
        detail: title ? stays?.detail : result.error,
        level: "warning",
      });
      return false;
    }
    stored = true;
    if (decouples && profile) {
      useDecoupleBar.getState().show({ profileId: profile.id, field, entry });
    }
    return true;
  } catch (error) {
    notify({
      cause: { app: "SettingsNotChanged" },
      title: i18n.t("settings.profileView.errors.save"),
      detail: String(error),
      level: "warning",
    });
    return false;
  } finally {
    answered?.(stored);
    await useSettingsStore.getState().refreshSettings();
    useSettingsStore.getState().setUpdating(updateKey, false);
  }
};

/** A Quit waits for it (`fieldSaves.ts`), with the refresh, after which a
 * second write may follow (a provider's address, then its model). */
const write: typeof writeNow = (...args) => saving(writeNow(...args));

/** `write` for a command of its own that changes `field`, or its entry
 * `entry`, in `scope`. */
export const writeWith = (
  scope: Scope,
  field: string,
  entry: string | undefined,
  command: () => Promise<Outcome>,
): Promise<boolean> => write(scope, field, entry, command);

/** Runs `change` once the changes of `field`, or of its entry `entry`, in
 * `scope` before it are over (`changeValue`, `changeEntry`). */
export const inTurnOf = <T>(
  scope: Scope,
  field: string,
  entry: string | undefined,
  change: () => Promise<T>,
): Promise<T> =>
  inTurn(
    entry === undefined ? placeOf(scope, field) : placeOf(scope, field, entry),
    change,
  );

/** Makes `planned`, a change of `field`, with `make`; where it would replace
 * a workflow the person changed, or a profile would follow the defaults'
 * and lose more with it, only after they said so. */
const guarded = (
  field: string,
  planned: PlannedChange,
  make: () => Promise<boolean>,
): Promise<boolean> =>
  makesWorkflow(field) ? guardWorkflows([planned], make) : make();

/** Sets `field` in `scope`; the page shows the new value at once, and a
 * read of the settings that began before doesn't take it back, so that a
 * change that follows builds on it. */
export const writeValue = (
  scope: Scope,
  field: string,
  value: unknown,
  describe?: Describe,
): Promise<boolean> =>
  guarded(field, { kind: "set_value", scope, field, value: json(value) }, () =>
    storeValue(scope, field, value, describe),
  );

const storeValue = (
  scope: Scope,
  field: string,
  value: unknown,
  describe?: Describe,
): Promise<boolean> => {
  const place = placeOf(scope, field);
  const { showValue, valueAnswered } = useSettingsStore.getState();
  const number = showValue(
    place,
    (settings) =>
      patchScope(
        settings as unknown as LayeredSettings,
        scope,
        field,
        value,
      ) as unknown as AppSettings,
  );
  return write(
    scope,
    field,
    undefined,
    () => commands.setProfileValue(scope, field, json(value)),
    describe,
    (stored) => valueAnswered(place, number, stored),
  );
};

/** Changes `field` of `scope` from what it holds once the changes of it
 * before this one are over: a word added while another one is still being
 * stored joins it. */
export const changeValue = (
  scope: Scope,
  field: string,
  change: (value: unknown) => unknown,
): Promise<boolean> =>
  inTurn(placeOf(scope, field), () =>
    writeValue(scope, field, change(scopeValues(layered(), scope)?.[field])),
  );

/** Sets or adds entry `entryId` of list field `field` in `scope`. */
export const writeEntry = (
  scope: Scope,
  field: string,
  entryId: string,
  entry: unknown,
  describe?: Describe,
) =>
  guarded(
    field,
    {
      kind: "set_entry",
      scope,
      field,
      entry_id: entryId,
      entry: json(entry),
    },
    () =>
      write(
        scope,
        field,
        entryId,
        () => commands.setProfileEntry(scope, field, entryId, json(entry)),
        describe,
      ),
  );

/** Changes a part of entry `entryId` of list field `field` in `scope`: the
 * entry goes to the backend as a whole, so a change waits for those of the
 * same entry before it and builds on what is stored then. */
export const changeEntry = (
  scope: Scope,
  field: string,
  entryId: string,
  change: (entry: Record<string, unknown>) => unknown,
): Promise<boolean> =>
  inTurn(placeOf(scope, field, entryId), async () => {
    const list = scopeValues(layered(), scope)?.[field];
    const entry = Array.isArray(list)
      ? list.find((item) => item.id === entryId)
      : undefined;
    return entry ? writeEntry(scope, field, entryId, change(entry)) : false;
  });

/** DanyWhere: a refusal for a shortcut's combination as its sentence
 * (`shortcutRefusalText`, a start, hold or end shortcut by its keys or
 * name); any other keeps the generic title. */
export const describeShortcutRefusal: Describe = (error) => {
  const t = (key: string, options?: Record<string, unknown>) =>
    i18n.t(key, options);
  return shortcutRefusalText(
    error,
    t,
    storeKeyRefLabel(t),
    "",
    storeLayerName(t),
  );
};

/** Thrown by a scoped write whose refusal the notice already told, so the
 * caller rolls back without telling it again. */
export class RefusalShown extends Error {}

/** Removes entry `entryId` from the defaults, or switches it off in a
 * profile (P10). */
export const removeEntry = (scope: Scope, field: string, entryId: string) =>
  guarded(
    field,
    { kind: "remove_entry", scope, field, entry_id: entryId },
    () =>
      write(scope, field, entryId, () =>
        commands.removeProfileEntry(scope, field, entryId),
      ),
  );

/** What a coupling command answers: a refused reset names the value that
 * can't follow the defaults. */
type Coupled =
  | { status: "ok"; data: unknown }
  | { status: "error"; error: string | ResetRefused };

/** Runs a coupling command (reset, hold, …) and refreshes the settings.
 * `planned` says what it changes, and where that replaces a workflow the
 * person changed or takes a profile's own from it, they are asked first. */
export const runCoupling = (
  command: () => Promise<Coupled>,
  planned: PlannedChange[] = [],
): Promise<boolean> =>
  planned.some(couples)
    ? guardWorkflows(planned, () => coupling(command, planned))
    : coupling(command, planned);

/** The planned reset of `fields`, or of the entry `entry` of the first one,
 * in profile `id`. */
export const plannedReset = (
  id: string,
  fields: readonly string[],
  entry: string | undefined,
): PlannedChange =>
  entry === undefined
    ? { kind: "reset_values", id, fields: [...fields] }
    : { kind: "reset_entry", id, field: fields[0], entry_id: entry };

/** Whether `planned` touches a value a workflow is made from. */
const couples = (planned: PlannedChange): boolean => {
  if (planned.kind === "take_back_values")
    return planned.taken.some(
      ({ items, workflows }) =>
        workflows.length > 0 || items.some(({ field }) => makesWorkflow(field)),
    );
  if ("fields" in planned) return planned.fields.some(makesWorkflow);
  if ("field" in planned) return makesWorkflow(planned.field);
  return true;
};

/** Tells a refused coupling command: of a reset the value that can't follow
 * the defaults, which for one entry is that entry, and what can be done;
 * nothing was changed. Any other with its reason, as a sentence where it is
 * one about shortcuts, which the person can put right. */
const tellRefused = (
  error: string | ResetRefused,
  planned: readonly PlannedChange[],
) => {
  const reason = typeof error === "string" ? error : error.reason;
  const stays = staysRefusal(reason);
  if (stays) {
    notify({ cause: "person", ...stays, level: "warning" });
    return;
  }
  const why = describeShortcutRefusal(reason);
  const change = planned.length === 1 ? planned[0] : undefined;
  const value =
    typeof error !== "string"
      ? error.value
      : change?.kind === "reset_entry" && why
        ? { field: change.field, entry: change.entry_id }
        : null;
  const told = resetRefusalText(
    { reason, value },
    change && "id" in change ? change.id : undefined,
    useSettingsStore.getState().settings,
    why ?? reason,
  );
  notify({
    cause: told || why ? "person" : { app: "SettingsNotChanged" },
    title: told?.title ?? i18n.t("settings.profileView.errors.save"),
    detail: told?.detail ?? why ?? reason,
    level: "warning",
  });
};

const coupling = async (
  command: () => Promise<Coupled>,
  planned: readonly PlannedChange[],
): Promise<boolean> => {
  try {
    const result = await command();
    if (result.status === "error") {
      tellRefused(result.error, planned);
      return false;
    }
    promptOrdersCoupled(planned);
    return true;
  } catch (error) {
    notify({
      cause: { app: "SettingsNotChanged" },
      title: i18n.t("settings.profileView.errors.save"),
      detail: String(error),
      level: "warning",
    });
    return false;
  } finally {
    await useSettingsStore.getState().refreshSettings();
  }
};

export interface ProfileWriter {
  /** The page's scope; `null` outside one, where the old commands apply. */
  scope: Scope | null;
  setValue: (field: string, value: unknown) => Promise<boolean>;
  setEntry: (
    field: string,
    entryId: string,
    entry: unknown,
  ) => Promise<boolean>;
  removeEntry: (field: string, entryId: string) => Promise<boolean>;
}

/** The writes of the page's scope. */
export const useProfileWriter = (): ProfileWriter => {
  const scope = useSettingsScope();
  return {
    scope,
    setValue: (field, value) =>
      scope ? writeValue(scope, field, value) : Promise.resolve(false),
    setEntry: (field, entryId, entry) =>
      scope ? writeEntry(scope, field, entryId, entry) : Promise.resolve(false),
    removeEntry: (field, entryId) =>
      scope ? removeEntry(scope, field, entryId) : Promise.resolve(false),
  };
};
