// DanyWhere: settings for context from earlier dictations in the same window
// (`dictation_context.rs`, `window_capture.rs`). Since sidecar qa
// 2026-12-02_2350 (V4): the three limits in one row, the privacy note behind
// the section title's "i" (on the Post Process page), the excluded apps and
// the window titles folded under "Exceptions and Window Titles". Since
// sidecar qa 2026-12-08_1554 (part A): where the earlier dictations come
// from, the same window or the same app, as the section's first row.
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { TriangleAlert } from "lucide-react";
import {
  commands,
  type AutomationApp,
  type AutomationStatus,
  type ContextScope,
  type WindowTitleAccess,
} from "@/bindings";
import { SettingContainer, Textarea } from "@/components/ui";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { useDraft } from "../../../hooks/useDraft";
import { useScopedState } from "../../../hooks/useScopedDraft";
import { useSettings } from "../../../hooks/useSettings";
// DanyWhere: each row with its own profile wrapper (qa 2026-11-22_1603).
import { ScopedSetting } from "../profiles/scope/ScopedSetting";
import {
  DisclosureRow,
  useOpenByItself,
  useOwnHere,
} from "../post-processing/Collapsible";
import {
  LIMITS,
  filled,
  parseExcludedApps,
  parseLimit,
  titleAppGroups,
  type ContextSettings,
} from "./dictationContext";

type LimitKey = keyof typeof LIMITS;

/** The context settings of the scope around: what a row shows and how it
 * saves. Each row reads them itself, so under the defaults a deviating
 * profile's row (rendered in that profile's scope) shows that profile's. */
const useContextSettings = () => {
  const { getSetting, updateSetting, isUpdating } = useSettings();
  return {
    settings: filled(getSetting("dictation_context")),
    save: (next: ContextSettings) => updateSetting("dictation_context", next),
    disabled: isUpdating("dictation_context"),
  };
};

/** A whole-number limit, saved when the field loses focus. */
const LimitField: React.FC<{
  field: LimitKey;
  title: string;
  description: string;
  unit?: string;
}> = ({ field, title, description, unit }) => {
  const { t } = useTranslation();
  const { settings, save, disabled } = useContextSettings();
  const stored = settings[field];
  const { draft, type, put } = useDraft(String(stored));
  const [invalid, setInvalid] = useScopedState(false);
  const range = LIMITS[field];

  const commit = () => {
    const value = parseLimit(draft, range);
    if (value === null) {
      setInvalid(true);
      put(String(stored));
      return;
    }
    setInvalid(false);
    put(draft);
    if (value !== stored) save({ ...settings, [field]: value });
  };

  return (
    <SettingContainer
      title={title}
      description={description}
      descriptionMode="tooltip"
      layout="stacked"
      grouped={true}
    >
      <div className="flex items-center gap-2">
        <Input
          data-saves-on-blur
          variant="compact"
          className={`w-20 text-end ${invalid ? "border-invalid" : ""}`}
          inputMode="numeric"
          value={draft}
          aria-invalid={invalid}
          title={
            invalid
              ? t("settings.postProcessing.context.invalid", range)
              : undefined
          }
          onChange={(e) => {
            type(e.target.value);
            setInvalid(false);
          }}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
          disabled={disabled}
        />
        {unit && <span className="text-sm text-text/70">{unit}</span>}
      </div>
    </SettingContainer>
  );
};

const STATUS_KEYS: Record<AutomationStatus, string> = {
  allowed: "settings.postProcessing.context.statusAllowed",
  not_asked: "settings.postProcessing.context.statusNotAsked",
  denied: "settings.postProcessing.context.statusDenied",
  not_running: "settings.postProcessing.context.statusNotRunning",
  unknown: "settings.postProcessing.context.statusUnknown",
};

/** What this computer allows for window titles, read again whenever the
 * window comes back (from starting an app or from System Settings). */
const useWindowTitleAccess = () => {
  const [access, setAccess] = useState<WindowTitleAccess | null>(null);

  const load = useCallback(async () => {
    try {
      setAccess(await commands.getWindowTitleAccess());
    } catch (error) {
      console.error("Failed to read window title access:", error);
    }
  }, []);

  useEffect(() => {
    void load();
    const reload = () => void load();
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [load]);

  return { access, load };
};

/** Whether a running app waits for "Allow …": window titles by asking
 * apps (a Mac without Accessibility) and one of them not asked yet. */
const waitsForAllow = (access: WindowTitleAccess | null): boolean =>
  access !== null &&
  access.supported &&
  !access.accessibility &&
  access.apps.some((app) => app.running && app.status === "not_asked");

/** Where window titles come from on this computer, and on a Mac without
 * Accessibility the apps DanyWhere may ask for theirs: the running ones, and
 * below them the installed ones that aren't running (macOS can only ask
 * about a running app). */
const WindowTitles: React.FC<{
  access: WindowTitleAccess | null;
  load: () => Promise<void>;
}> = ({ access, load }) => {
  const { t } = useTranslation();
  const [asking, setAsking] = useState<string | null>(null);

  if (!access) return null;

  const ask = async (bundleId: string) => {
    setAsking(bundleId);
    try {
      await commands.requestWindowTitleAccess(bundleId);
    } finally {
      setAsking(null);
      await load();
    }
  };

  const automation = access.supported && !access.accessibility;
  const { running, notRunning } = titleAppGroups(access.apps);

  const row = (app: AutomationApp) => (
    <div
      key={app.bundle_id}
      className="flex items-center justify-between gap-3"
    >
      <div className="min-w-0">
        <p className="text-sm font-medium">{app.name}</p>
        <p className="text-xs text-ink-3">{t(STATUS_KEYS[app.status])}</p>
      </div>
      {app.running && app.status === "not_asked" && (
        <Button
          size="sm"
          variant="secondary"
          onClick={() => void ask(app.bundle_id)}
          disabled={asking !== null}
        >
          {t("settings.postProcessing.context.allow")}
        </Button>
      )}
    </div>
  );

  return (
    <SettingContainer
      title={t("settings.postProcessing.context.windowTitles")}
      description={
        !access.supported
          ? t("settings.postProcessing.context.windowTitlesUnsupported")
          : automation
            ? t("settings.postProcessing.context.windowTitlesAutomation")
            : t("settings.postProcessing.context.windowTitlesAvailable")
      }
      descriptionMode="inline"
      layout="stacked"
      grouped={true}
    >
      {automation && (
        <div className="space-y-2">
          {running.map(row)}
          {notRunning.length > 0 && (
            <>
              <p className="pt-2 text-xs font-medium text-ink-3">
                {t("settings.postProcessing.context.windowTitlesNotRunning")}
              </p>
              {notRunning.map(row)}
            </>
          )}
          <p className="text-xs text-ink-3">
            {t("settings.postProcessing.context.windowTitlesOtherApps")}
          </p>
        </div>
      )}
    </SettingContainer>
  );
};

/** The apps whose windows never give context, one per line. */
const ExcludedApps: React.FC = () => {
  const { t } = useTranslation();
  const { settings, save, disabled } = useContextSettings();
  const storedApps = settings.excluded_apps.join("\n");
  const { draft, type, put } = useDraft(storedApps);

  return (
    <SettingContainer
      title={t("settings.postProcessing.context.excludedApps")}
      description={t("settings.postProcessing.context.excludedAppsDescription")}
      descriptionMode="tooltip"
      layout="stacked"
      grouped={true}
    >
      <Textarea
        data-saves-on-blur
        variant="compact"
        className="w-full"
        value={draft}
        onChange={(e) => type(e.target.value)}
        onBlur={() => {
          put(draft);
          const apps = parseExcludedApps(draft);
          if (apps.join("\n") !== storedApps) {
            save({ ...settings, excluded_apps: apps });
          }
        }}
        disabled={disabled}
      />
    </SettingContainer>
  );
};

/** Where earlier dictations come from (`ContextScope`): the same window,
 * told by its app and its title, or the same app with all its windows. With
 * the same app chosen, a line under the row says what goes along then: the
 * case the same window keeps out. Where this computer captures no window at
 * all (`supported` false: Linux for now), neither choice gives context, so
 * the row is greyed out and says why. */
const PlaceOfEarlierDictations: React.FC<{
  access: WindowTitleAccess | null;
}> = ({ access }) => {
  const { t } = useTranslation();
  const { settings, save, disabled } = useContextSettings();
  const unsupported = access !== null && !access.supported;
  const options: { value: ContextScope; label: string }[] = [
    {
      value: "window",
      label: t("settings.postProcessing.context.scope.options.window"),
    },
    {
      value: "app",
      label: t("settings.postProcessing.context.scope.options.app"),
    },
  ];

  return (
    <>
      <SettingContainer
        title={t("settings.postProcessing.context.scope.title")}
        description={t("settings.postProcessing.context.scope.description")}
        descriptionMode="tooltip"
        grouped={true}
        disabled={unsupported}
      >
        <Dropdown
          ariaLabel={t("settings.postProcessing.context.scope.title")}
          options={options}
          selectedValue={settings.scope}
          onSelect={(value) => {
            if (value !== settings.scope) {
              save({ ...settings, scope: value as ContextScope });
            }
          }}
          disabled={disabled || unsupported}
        />
      </SettingContainer>
      {unsupported ? (
        <p className="px-4 pb-2 text-xs text-ink-3">
          {t("settings.postProcessing.context.windowTitlesUnsupported")}
        </p>
      ) : (
        settings.scope === "app" && (
          <p
            data-context-app-hint
            className="flex items-start gap-1.5 px-4 pb-2 text-xs text-ink-3"
          >
            <TriangleAlert
              className="mt-px size-3.5 shrink-0 text-warning"
              aria-hidden="true"
            />
            <span>{t("settings.postProcessing.context.scope.appHint")}</span>
          </p>
        )
      )}
    </>
  );
};

/** The profile values under "Exceptions and Window Titles". */
const EXCEPTION_FIELDS = ["context_excluded_apps"] as const;

/** The place of earlier dictations, the limits, the exclusion list and the
 * window titles. Each of the five profile values has its own wrapper; the
 * window titles (what this computer allows) are no profile value. The place
 * comes first, in a row of its own. The three limits share one row; the
 * exceptions are folded and open by themselves when an app waits for
 * "Allow …" or the page's profile has excluded apps of its own. */
export const DictationContextSettings: React.FC = () => {
  const { t } = useTranslation();
  const { settings } = useContextSettings();
  const { access, load } = useWindowTitleAccess();
  const ownExceptions = useOwnHere(EXCEPTION_FIELDS);
  const [exceptionsOpen, toggleExceptions] = useOpenByItself(
    ownExceptions || waitsForAllow(access),
  );

  return (
    <>
      <ScopedSetting field="context_scope">
        <PlaceOfEarlierDictations access={access} />
      </ScopedSetting>
      {/* In a third of the row, the wrappers' lines under each field (all
          profiles follow, + Profile; a deviating profile's value) wrap:
          their growing text takes the cell's width but for the chain icon
          before it (0.875rem and a 0.5rem gap), so what follows it goes to
          the next line instead of squeezing the text to nothing. The
          layers icon under the defaults (`data-row-action`) leaves the
          title line and sits at the end of the field's line, out of the
          flow: beside a long title it would wrap to a line of its own and
          push that cell's field below the other two, and in a corner of
          the title it would cover a title of two lines.
          A title that wraps (Russian, French, Polish … at this width) must
          not push its field below the other two either: the row is a grid
          of three rows, title, field and what follows (a profile's line),
          and every wrapper from a cell down to its setting's title line
          (`data-setting-title`) shares them as a subgrid. So the fields
          start at one height, and a short title sits right above its
          field. */}
      <div
        data-context-limits
        className="grid grid-cols-3 items-start [&>*]:row-span-3 [&_*:has([data-setting-title])]:grid [&_*:has([data-setting-title])]:grid-rows-subgrid [&_*_*:has([data-setting-title])]:row-span-2 [&_[data-setting-title]]:self-end [&_.flex-wrap>.flex-1]:basis-[calc(100%-1.5rem)] [&_div:has(>div>[data-row-action])]:relative [&_[data-row-action]]:absolute [&_[data-row-action]]:bottom-2 [&_[data-row-action]]:end-2"
      >
        <ScopedSetting field="context_age_limit_minutes">
          <LimitField
            field="age_limit_minutes"
            title={t("settings.postProcessing.context.ageLimit")}
            description={t(
              "settings.postProcessing.context.ageLimitDescription",
              LIMITS.age_limit_minutes,
            )}
            unit={t("settings.postProcessing.context.minutes")}
          />
        </ScopedSetting>
        <ScopedSetting field="context_max_entries">
          <LimitField
            field="max_entries"
            title={t("settings.postProcessing.context.maxEntries")}
            description={t(
              "settings.postProcessing.context.maxEntriesDescription",
              LIMITS.max_entries,
            )}
          />
        </ScopedSetting>
        <ScopedSetting field="context_char_budget">
          <LimitField
            field="char_budget"
            title={t("settings.postProcessing.context.charBudget")}
            description={t(
              "settings.postProcessing.context.charBudgetDescription",
              LIMITS.char_budget,
            )}
          />
        </ScopedSetting>
      </div>
      <DisclosureRow
        label={t("settings.postProcessing.context.exceptions")}
        summary={settings.excluded_apps.join(", ")}
        open={exceptionsOpen}
        onToggle={toggleExceptions}
      >
        <ScopedSetting field="context_excluded_apps">
          <ExcludedApps />
        </ScopedSetting>
        <WindowTitles access={access} load={load} />
      </DisclosureRow>
    </>
  );
};
