// DanyWhere: one setting of a page, with what the page's scope adds to it
// (qa 2026-11-19_1711, sketches 2 and 3 and the settings view; quieter
// since V3 of qa 2026-12-02_2350, "Profilzeilen nur, wo ein Profil
// abweicht"):
//
// - in a profile (the profile view, P4, P7.3): a coupled value shows no
//   line, only a faint chain on the row's start edge while the row is
//   hovered or focused; an own value has the petrol edge and its state in
//   the row, under the title: a petrol pill "own value ↺" with its reset,
//   then "Default: …" or "same as default". A click on the whole chain
//   holds the value without changing it, a click on the broken one couples
//   it again. A list shows its own entries one by one (P10). A row that
//   isn't a `SettingContainer` (a list editor) gets the state as a line
//   below it.
// - under the defaults (the settings view, P7.1, P7.2): the profiles that
//   deviate, each with its own control (the same component, in that
//   profile's scope) and a reset, or for a large setting (or a control
//   that draws nothing in that profile) a summary with "Open in …", which
//   opens the profile's page and jumps to the setting there. The profiles
//   that follow aren't named (the page says once that a value applies to
//   every profile not named); a quiet layers button at the row's end
//   (`DeviateMenu`) gives one of them its own value here, starting from
//   the default.
//
// The same wrapper serves every setting: it knows the setting only by the
// serde names of its fields (and an entry), as the backend does.
import React, { useRef } from "react";
import { useTranslation } from "react-i18next";
import { ArrowRight, Link2, Link2Off, RotateCcw } from "lucide-react";
import { commands, type JsonValue } from "@/bindings";
import { useSettingsStore } from "@/stores/settingsStore";
import { useProfiles } from "@/hooks/useProfiles";
import {
  combinedState,
  deviation,
  entriesOf,
  entryState,
  fieldState,
  ownValues,
  type EntryState,
  type LayeredProfile,
  type LayeredSettings,
  type ValueState,
} from "@/lib/profileScope";
import { fieldInfo, pageOfValue } from "@/lib/profileFields";
import { kindOf, useFieldKinds } from "./fieldKinds";
import { plannedReset, runCoupling } from "./profileWriter";
import {
  ScopedRowSlotsProvider,
  SettingRowOverrideProvider,
  SettingsScopeProvider,
  useOpenProfilePage,
  useScopedRowSlotsOwner,
  useSettingsScope,
} from "./SettingsScope";
import { DeviateMenu } from "./DeviateMenu";
import { useValueLabels } from "./useValueLabels";
import { useJumpHighlight } from "./useJumpHighlight";
import { openInTarget } from "@/lib/settingJump";
import { useShowsAnything } from "@/hooks/useShowsAnything";
import { deviatingRow, wrapperShows } from "@/lib/renderedContent";

export interface ScopedSettingProps {
  /** The profile value or values the setting shows (serde names). */
  field: string | readonly string[];
  /** With one list field: the entry the setting shows (a shortcut, a
   * provider's model). */
  entry?: string;
  /** What a deviating profile shows under the defaults instead of its own
   * control (P7.2); large settings of the registry get the entries or the
   * value as text when this is missing. */
  summary?: (values: Record<string, unknown>) => string;
  /** Under the defaults, a deviating profile shows its value as text, with
   * "Open in …", instead of its own control: for controls that get the
   * scope's values as props from around them (the provider's settings). */
  textOnly?: boolean;
  /** Shown in a profile only, never under the defaults. */
  profileOnly?: boolean;
  children: React.ReactNode;
}

const asList = (field: string | readonly string[]): readonly string[] =>
  typeof field === "string" ? [field] : field;

/** The raw settings: the defaults and every profile, unscoped. */
const useLayered = (): LayeredSettings | null =>
  useSettingsStore((s) => s.settings as unknown as LayeredSettings | null);

const stateOfEntry = (state: EntryState): ValueState =>
  state === "coupled" ? "coupled" : state === "own_equal" ? "own_equal" : "own";

/** Couples the setting of `profileId` again: its fields, or its entry. */
const resetIn = (
  profileId: string,
  fields: readonly string[],
  entry: string | undefined,
) =>
  runCoupling(
    () =>
      entry !== undefined
        ? commands.resetProfileEntry(profileId, fields[0], entry)
        : commands.resetProfileValues(profileId, [...fields]),
    [plannedReset(profileId, fields, entry)],
  );

/** Holds the setting of `profileId` as its own without changing it (P4). */
const holdIn = (
  profile: LayeredProfile,
  fields: readonly string[],
  entry: string | undefined,
) =>
  runCoupling(async () => {
    if (entry !== undefined) {
      const value = entriesOf(
        kindOf(fields[0]),
        profile.values[fields[0]],
      ).find(([id]) => id === entry)?.[1];
      return commands.setProfileEntry(
        { kind: "profile", id: profile.id },
        fields[0],
        entry,
        (value ?? null) as JsonValue,
      );
    }
    for (const field of fields) {
      const result = await commands.holdProfileValue(profile.id, field);
      if (result.status === "error") return result;
    }
    return { status: "ok" as const, data: null };
  });

export const ScopedSetting: React.FC<ScopedSettingProps> = (props) => {
  const scope = useSettingsScope();
  const layered = useLayered();
  // Re-render once the backend said how the fields couple.
  useFieldKinds((s) => s.kinds);
  if (!scope || !layered?.default_values) return <>{props.children}</>;
  if (scope.kind === "profile") {
    const profile = layered.profiles?.find((p) => p.id === scope.id);
    if (!profile) return <>{props.children}</>;
    return (
      <InProfile
        {...props}
        profile={profile}
        defaults={layered.default_values}
      />
    );
  }
  if (props.profileOnly) return null;
  return (
    <UnderDefaults
      {...props}
      profiles={layered.profiles ?? []}
      defaults={layered.default_values}
    />
  );
};

// ---- the profile view ------------------------------------------------------

/** How a setting lights up after a jump from the page "Profile" (B5): the
 * accent's background and an inner ring, fading in and out unless the
 * system asks for less motion. */
const JUMP_LIT = "bg-logo-primary/15 inset-ring-2 inset-ring-logo-primary/60";
const JUMP_FADE =
  "motion-safe:transition-[background-color,box-shadow] motion-safe:duration-300";

interface InProfileProps extends ScopedSettingProps {
  profile: LayeredProfile;
  defaults: Record<string, unknown>;
}

const InProfile: React.FC<InProfileProps> = ({
  field,
  entry,
  profile,
  defaults,
  children,
}) => {
  const fields = asList(field);
  const states = fields.map((name) =>
    entry !== undefined
      ? stateOfEntry(entryState(profile, defaults, name, kindOf(name), entry))
      : fieldState(profile, defaults, name, kindOf(name)),
  );
  const state = combinedState(states);
  const own = state !== "coupled";
  // A setting this device doesn't show gets no state either; a wrapper
  // without a setting stands for a control elsewhere and shows.
  const [content, settingShows] = useShowsAnything();
  const shows = wrapperShows(children != null, settingShows);
  // A wrapper without a setting has no row to hover: its state stays a
  // line in words, the chain at its start.
  const standsAlone = children == null;
  const wrapper = useRef<HTMLDivElement>(null);
  const lit = useJumpHighlight(wrapper, profile.id, fields, entry, shows);
  const toggle = () =>
    own
      ? void resetIn(profile.id, fields, entry)
      : void holdIn(profile, fields, entry);
  const note =
    own && !standsAlone ? (
      <StateNote
        fields={fields}
        entry={entry}
        state={state}
        profile={profile}
        defaults={defaults}
      />
    ) : null;
  const [slots, inRow] = useScopedRowSlotsOwner(null, note);
  return (
    <div
      ref={wrapper}
      className={`group/scope relative border-s-2 ${own ? "border-logo-primary" : "border-transparent"} ${
        shows ? "" : "hidden"
      } ${JUMP_FADE} ${lit ? JUMP_LIT : ""}`}
    >
      <ScopedRowSlotsProvider value={slots}>
        <div ref={content}>{children}</div>
      </ScopedRowSlotsProvider>
      {shows && standsAlone && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 px-4 pb-2">
          <ChainButton own={own} onClick={toggle} />
          <StateNote
            fields={fields}
            entry={entry}
            state={state}
            profile={profile}
            defaults={defaults}
          />
        </div>
      )}
      {shows && !standsAlone && (
        <>
          <ChainButton own={own} onClick={toggle} onEdge />
          {note && !inRow && <div className="px-4 pb-2">{note}</div>}
        </>
      )}
    </div>
  );
};

interface StateNoteProps {
  fields: readonly string[];
  entry?: string;
  state: ValueState;
  profile: LayeredProfile;
  defaults: Record<string, unknown>;
}

/** The value's state in one line: "own value ↺" as a petrol pill with its
 * reset, like a list's own entries after it, then "Default: …" (or "same
 * as the default"); a coupled value says "Default" (only where it has no
 * row of its own). The reset sits in the pill so it never wraps onto a
 * line of its own. */
const StateNote: React.FC<StateNoteProps> = ({
  fields,
  entry,
  state,
  profile,
  defaults,
}) => {
  const { t } = useTranslation();
  const labels = useValueLabels();
  const own = state !== "coupled";
  const single = fields.length === 1 ? fields[0] : null;
  const isList =
    single !== null && entry === undefined && kindOf(single).kind !== "value";

  // "Default: …" for the value, the entry, or each own value that differs.
  const defaultValue =
    state === "own" ? labels.defaultText(fields, entry, profile) : null;
  const defaultText =
    defaultValue === null
      ? null
      : t("settings.profileView.state.defaultIs", { value: defaultValue });

  // A list's own entries, one by one (P10).
  const ownEntries =
    isList && single !== null
      ? ownValues(profile).filter((value) => value.field === single)
      : [];

  return (
    <div className="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs">
      {own ? (
        <span className="inline-flex items-center gap-0.5 rounded-full bg-logo-primary/10 ps-2 pe-0.5 py-px font-medium text-logo-primary">
          {t("settings.profileView.state.own")}
          <button
            type="button"
            onClick={() => void resetIn(profile.id, fields, entry)}
            title={t("settings.profileView.resetTooltip")}
            aria-label={t("settings.profileView.reset")}
            className="rounded-full p-0.5 text-logo-primary/70 hover:bg-logo-primary/20 hover:text-logo-primary cursor-pointer"
          >
            <RotateCcw className="size-3" aria-hidden="true" />
          </button>
        </span>
      ) : (
        <span className="text-ink-3">
          {t("settings.profileView.state.coupled")}
        </span>
      )}
      {/* After the pill without a "·": the pill separates, and a line that
          wraps doesn't start with one. */}
      {defaultText && <span className="text-ink-3">{defaultText}</span>}
      {state === "own_equal" && (
        <span className="text-ink-3">
          {t("settings.profileView.state.sameAsDefault")}
        </span>
      )}
      {ownEntries.map((value) => {
        const entryValue = entriesOf(
          kindOf(value.field),
          value.off ? defaults[value.field] : profile.values[value.field],
        ).find(([id]) => id === value.entry)?.[1];
        const name = labels.entryName(
          value.field,
          value.entry ?? "",
          entryValue,
        );
        return (
          <span
            key={`${value.entry}-${value.off ? "off" : "own"}`}
            className="inline-flex items-center gap-1 rounded-full bg-logo-primary/10 ps-2 pe-1 py-0.5"
          >
            <span className={value.off ? "line-through text-ink-3" : ""}>
              {name}
            </span>
            <span className="text-ink-3">
              {value.off
                ? t("settings.profileView.state.entryOff")
                : t("settings.profileView.state.entryOwn")}
            </span>
            <button
              type="button"
              onClick={() =>
                void resetIn(profile.id, [value.field], value.entry)
              }
              title={t("settings.profileView.resetTooltip")}
              aria-label={t("settings.profileView.resetEntry", { name })}
              className="rounded-full p-0.5 text-ink-3 hover:text-logo-primary cursor-pointer"
            >
              <RotateCcw className="size-3" aria-hidden="true" />
            </button>
          </span>
        );
      })}
    </div>
  );
};

/** The chain: whole while coupled, broken in petrol for an own value. A
 * click holds a coupled value or couples an own one again (P4). `onEdge`:
 * a small round button on the start edge of the setting's row, shown while
 * the row (`group/scope`) is hovered or holds the focus. */
export const ChainButton: React.FC<{
  own: boolean;
  onClick: () => void;
  onEdge?: boolean;
}> = ({ own, onClick, onEdge = false }) => {
  const { t } = useTranslation();
  const label = own
    ? t("settings.profileView.chain.couple")
    : t("settings.profileView.chain.hold");
  const Icon = own ? Link2Off : Link2;
  if (onEdge) {
    return (
      <button
        type="button"
        onClick={onClick}
        title={label}
        aria-label={label}
        // Centred on the 2 px edge, and on a row of 48 px.
        className={`absolute start-[-11px] top-3.5 z-10 grid size-5 place-items-center rounded-full border bg-background cursor-pointer opacity-0 transition-opacity group-hover/scope:opacity-100 group-focus-within/scope:opacity-100 focus-visible:opacity-100 ${
          own
            ? "border-logo-primary text-logo-primary hover:bg-logo-primary/10"
            : "border-line-strong text-ink-3 hover:border-logo-primary hover:text-logo-primary"
        }`}
      >
        <Icon className="size-3" aria-hidden="true" />
      </button>
    );
  }
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={label}
      className={`rounded p-0.5 cursor-pointer hover:bg-logo-primary/10 ${
        own ? "text-logo-primary" : "text-ink-3"
      }`}
    >
      <Icon className="size-4" aria-hidden="true" />
    </button>
  );
};

// ---- the settings view under the defaults ----------------------------------

/** A deviating profile's own control under a default, or its value as text
 * when the control draws nothing in that profile (`deviatingRow`), so the
 * profile and its reset don't vanish. */
const DeviatingControl: React.FC<{
  control: React.ReactNode;
  summary: React.ReactNode;
  reset: React.ReactNode;
}> = ({ control, summary, reset }) => {
  const [content, controlShows] = useShowsAnything();
  const showsControl = deviatingRow(false, controlShows) === "control";
  return (
    <>
      <div
        className={`flex items-center gap-2 ${showsControl ? "" : "hidden"}`}
      >
        <div ref={content} className="min-w-0 flex-1">
          {control}
        </div>
        {reset}
      </div>
      {!showsControl && summary}
    </>
  );
};

interface UnderDefaultsProps extends ScopedSettingProps {
  profiles: readonly LayeredProfile[];
  defaults: Record<string, unknown>;
}

const UnderDefaults: React.FC<UnderDefaultsProps> = ({
  field,
  entry,
  summary,
  textOnly = false,
  profiles,
  defaults,
  children,
}) => {
  const { t } = useTranslation();
  const { displayName } = useProfiles();
  const openProfilePage = useOpenProfilePage();
  const { valueLabel, entryName, fieldLabel, offEntryText } = useValueLabels();
  // A setting this device doesn't show gets no profiles under it either; a
  // wrapper without a setting stands for a control elsewhere and shows.
  const [content, settingShows] = useShowsAnything();
  const shows = wrapperShows(children != null, settingShows);
  const standsAlone = children == null;

  const fields = asList(field);
  const deviating = new Set<string>();
  for (const name of fields) {
    for (const profile of deviation(profiles, name, entry).own) {
      deviating.add(profile.id);
    }
  }
  const own = profiles.filter((p) => deviating.has(p.id));
  const following = profiles.filter((p) => !deviating.has(p.id));
  const choices = following.map((profile) => ({
    id: profile.id,
    name: displayName(profile),
  }));
  const deviateFor = (profileId: string) => {
    const profile = following.find((p) => p.id === profileId);
    if (profile) void holdIn(profile, fields, entry);
  };
  // The quiet layers button at the end of the setting's row, while a
  // profile still follows here. `-me-2` takes it into the row's padding.
  const action =
    choices.length > 0 && !standsAlone ? (
      <DeviateMenu profiles={choices} onChoose={deviateFor} className="-me-2" />
    ) : null;
  const [slots, inRow] = useScopedRowSlotsOwner(action, null);
  if (profiles.length === 0) return <>{children}</>;
  const large =
    summary !== undefined ||
    textOnly ||
    (fields.length === 1 && entry === undefined && fieldInfo(fields[0])?.large);
  const page = pageOfValue(fields[0], entry);

  const summaryOf = (profile: LayeredProfile): string => {
    if (summary) return summary(profile.values);
    // Several values: the own ones, each with its name.
    if (fields.length > 1) {
      return fields
        .filter((name) => deviation([profile], name).own.length > 0)
        .map(
          (name) =>
            `${fieldLabel(name)}: ${valueLabel(name, profile.values[name], profile.values)}`,
        )
        .join(" · ");
    }
    const single = fields[0];
    const kind = kindOf(single);
    // One entry: its value.
    if (entry !== undefined) {
      const value = entriesOf(kind, profile.values[single]).find(
        ([id]) => id === entry,
      )?.[1];
      if (value === undefined) return offEntryText(single, entry);
      if (typeof value === "object" && value !== null) {
        // A provider's settings: its address; another entry: its name.
        const address = (value as Record<string, unknown>).base_url;
        return typeof address === "string" && address
          ? address
          : entryName(single, entry, value);
      }
      return valueLabel(single, value, profile.values, entry);
    }
    if (kind.kind === "value")
      return valueLabel(single, profile.values[single], profile.values);
    const mine = ownValues(profile).filter((v) => v.field === single);
    const names = (off: boolean) =>
      mine
        .filter((v) => Boolean(v.off) === off)
        .map((v) =>
          entryName(
            single,
            v.entry ?? "",
            entriesOf(
              kind,
              off ? defaults[single] : profile.values[single],
            ).find(([id]) => id === v.entry)?.[1],
          ),
        );
    const parts: string[] = [];
    const ownNames = names(false);
    const offNames = names(true);
    if (ownNames.length) {
      parts.push(
        t("settings.profileView.state.ownEntries", {
          names: ownNames.join(", "),
        }),
      );
    }
    if (offNames.length) {
      parts.push(
        t("settings.profileView.state.offEntries", {
          names: offNames.join(", "),
        }),
      );
    }
    return parts.join(" · ");
  };

  // A block that isn't one row (a list editor) keeps a strip at its end
  // free for the button, at the same place as in a row: 20 px plus the
  // block's own 16 px, the button 8 px from the edge.
  const ownStrip = action !== null && !inRow;

  return (
    <div
      className={`group/scope relative ${ownStrip ? "pe-5" : ""} ${
        shows ? "" : "hidden"
      }`}
    >
      <ScopedRowSlotsProvider value={slots}>
        <div ref={content}>{children}</div>
      </ScopedRowSlotsProvider>
      {ownStrip && <div className="absolute end-4 top-2">{action}</div>}
      {own.length > 0 && (
        // pe-2: the resets sit in the column of the layers button.
        <div className="flex flex-col gap-1 ps-8 pe-2 pb-2">
          {own.map((profile) => {
            const tag = (
              <span className="inline-flex min-w-0 items-center gap-1 font-medium text-logo-primary">
                <Link2Off className="size-3.5 shrink-0" aria-hidden="true" />
                <span className="truncate">{displayName(profile)}</span>
              </span>
            );
            const reset = (
              <button
                type="button"
                onClick={() => void resetIn(profile.id, fields, entry)}
                title={t("settings.profileView.deviations.resetFor", {
                  name: displayName(profile),
                })}
                aria-label={t("settings.profileView.deviations.resetFor", {
                  name: displayName(profile),
                })}
                className="grid size-6 shrink-0 place-items-center rounded-md text-ink-3 hover:text-logo-primary hover:bg-logo-primary/10 cursor-pointer"
              >
                <RotateCcw className="size-4" aria-hidden="true" />
              </button>
            );
            const summaryRow = (
              <div
                key={profile.id}
                className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm"
              >
                {tag}
                <span className="min-w-0 flex-1 truncate text-xs text-ink-3">
                  {summaryOf(profile)}
                </span>
                {openProfilePage && (
                  <button
                    type="button"
                    // It jumps to the setting there, like the page "Profile".
                    onClick={() =>
                      openProfilePage(
                        profile.id,
                        page,
                        openInTarget(
                          profile.id,
                          fields,
                          entry,
                          fields.filter(
                            (name) =>
                              deviation([profile], name, entry).own.length > 0,
                          ),
                        ),
                      )
                    }
                    className="inline-flex shrink-0 items-center gap-1 rounded-md border border-line px-2 py-0.5 text-xs hover:border-logo-primary hover:bg-logo-primary/10 cursor-pointer"
                  >
                    <ArrowRight
                      className="size-3 rtl:rotate-180"
                      aria-hidden="true"
                    />
                    {t("settings.profileView.deviations.openIn", {
                      name: displayName(profile),
                    })}
                  </button>
                )}
                {reset}
              </div>
            );
            if (large) return summaryRow;
            return (
              <DeviatingControl
                key={profile.id}
                summary={summaryRow}
                reset={reset}
                control={
                  <SettingsScopeProvider
                    scope={{ kind: "profile", id: profile.id }}
                  >
                    <SettingRowOverrideProvider value={{ title: tag }}>
                      {children}
                    </SettingRowOverrideProvider>
                  </SettingsScopeProvider>
                }
              />
            );
          })}
        </div>
      )}
      {/* A wrapper without a setting (the speech model's, under the Models
          page's title) has no row to hover: its button shows its words. */}
      {standsAlone && choices.length > 0 && (
        <div className="px-4 pb-2">
          <DeviateMenu profiles={choices} onChoose={deviateFor} look="text" />
        </div>
      )}
    </div>
  );
};
