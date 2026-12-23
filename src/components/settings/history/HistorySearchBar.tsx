// DanyWhere: the search fields above History (`history_search.rs`): the
// text, the app it was dictated in, its window's title (or a transcribed
// file's name), and the toggles for regular expressions, case and whole
// words; since V5 (2026-12-03) also the filters ★, ✨ and "with an
// instruction", which the backend applies too. The app and the title are two
// fields since sidecar qa 2026-12-08_1554 (part D): each looks at its own
// part, and nothing at the line "App – Title" as a whole. Each of the two
// has a list of what History was dictated in (user, 2026-12-23), to choose
// from (`placeChoice.ts`); what is chosen stands as marks below the fields,
// and what is only typed searches as before. Beside the app
// stands the choice "Profile" (`profileChoice.ts`), which narrows with the
// fields and the filters.
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  AppWindow,
  CaseSensitive,
  FileAudio,
  FileText,
  MessageSquareText,
  PanelTop,
  Regex,
  Search,
  Sparkles,
  Star,
  WholeWord,
  X,
} from "lucide-react";
import { commands, type ChosenApp } from "@/bindings";
import { titleWhenCut } from "@/lib/cutText";
import type {
  AppChoice,
  PatternField,
  SearchFields,
  WindowChoice,
} from "./historySearch";
import {
  appId,
  idsToTell,
  toggleApp,
  toggleWindow,
  windowId,
  windowName,
  withoutLastApp,
  withoutLastWindow,
} from "./placeChoice";
import { Combobox, type ComboboxOption } from "../../ui/Combobox";
import { Dropdown } from "../../ui/Dropdown";
import { SearchField } from "../../ui/SearchField";
import {
  choiceOfValue,
  valueOfChoice,
  type ProfileOption,
} from "./profileChoice";

const Toggle: React.FC<{
  active: boolean;
  onClick: () => void;
  title: string;
  children: React.ReactNode;
}> = ({ active, onClick, title, children }) => (
  <button
    type="button"
    onClick={onClick}
    title={title}
    aria-label={title}
    aria-pressed={active}
    className={`p-1.5 rounded-md border flex items-center justify-center transition-colors cursor-pointer ${
      active
        ? "border-logo-primary bg-logo-primary/15 text-logo-primary"
        : "border-transparent text-ink-3 hover:text-logo-primary"
    }`}
  >
    {children}
  </button>
);

const APP_ICON = <AppWindow width={13} height={13} />;
const WINDOW_ICON = <PanelTop width={13} height={13} />;
const FILE_ICON = <FileAudio width={13} height={13} />;

/** A value chosen from one of the lists, with the button that takes it
 * away. Its text breaks into two lines at most; what is longer still shows
 * whole when one points at it. */
const Mark: React.FC<{
  icon: React.ReactNode;
  name: string;
  hint: string | null;
  onRemove: () => void;
}> = ({ icon, name, hint, onRemove }) => {
  const { t } = useTranslation();
  const whole = hint === null ? name : `${name} · ${hint}`;
  const remove = t("settings.history.search.removeChoice", { name: whole });
  return (
    <li className="flex min-w-0 max-w-full items-start gap-1 rounded-md border border-logo-primary bg-logo-primary/15 ps-2 pe-1 py-0.5 text-xs text-ink-2">
      <span aria-hidden="true" className="mt-0.5 shrink-0">
        {icon}
      </span>
      <span
        data-may-cut=""
        dir="auto"
        onMouseEnter={(event) => titleWhenCut(event)}
        className="line-clamp-2 min-w-0 break-words"
      >
        {name}
        {hint !== null && <span className="text-ink-3">{` · ${hint}`}</span>}
      </span>
      <button
        type="button"
        onClick={(event) => {
          const own = event.currentTarget;
          if (document.activeElement === own) focusBeside(own);
          onRemove();
        }}
        title={remove}
        aria-label={remove}
        className="shrink-0 cursor-pointer rounded p-0.5 text-ink-3 hover:text-logo-primary"
      >
        <X width={12} height={12} />
      </button>
    </li>
  );
};

/** The keyboard goes on from a mark taken away: to the next one, else to
 * the one before, else to the search's first field. */
const focusBeside = (button: HTMLElement) => {
  const all = [
    ...(button.closest("ul")?.querySelectorAll<HTMLElement>("button") ?? []),
  ];
  const at = all.indexOf(button);
  const next =
    all[at + 1] ??
    all[at - 1] ??
    button.closest("[data-history-search]")?.querySelector("input");
  next?.focus();
};

/** What the lists hold: the known app or window beside what is shown. */
type AppOption = ComboboxOption & { choice: AppChoice };
type WindowOption = ComboboxOption & { choice: WindowChoice };

/** The search fields; `invalid` marks the field whose regular expression
 * doesn't compile. `profiles`: the choice "Profile"'s entries after "All
 * profiles"; `onProfilesOpen`: its list opens, so the profiles History
 * knows are read again. `asked`: the place the window was asked for; each
 * asking for the search puts the cursor into the text's field and marks what
 * is in it. `onlyApp`: History shows one app's dictations alone, so the
 * list of windows holds that app's. `wide`: the form with the entry beside
 * the list, whose fields share one line where the language leaves room. */
export const HistorySearchBar: React.FC<{
  fields: SearchFields;
  onChange: (fields: SearchFields) => void;
  invalid: PatternField | null;
  profiles: ProfileOption[];
  onProfilesOpen?: () => void;
  asked?: { search?: true };
  onlyApp?: string | null;
  wide?: boolean;
}> = ({
  fields,
  onChange,
  invalid,
  profiles,
  onProfilesOpen,
  asked,
  onlyApp = null,
  wide = false,
}) => {
  const { t } = useTranslation();
  const textField = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!asked?.search) return;
    textField.current?.focus();
    textField.current?.select();
  }, [asked]);
  const set = (change: Partial<SearchFields>) =>
    onChange({ ...fields, ...change });
  const clear = t("settings.history.search.clear");
  const chosenIds = idsToTell(fields.apps);
  const sayCount = (count: number) =>
    t("settings.history.entriesCount", { count });
  const loadApps = async (): Promise<AppOption[]> => {
    const result = await commands.getHistoryApps();
    if (result.status !== "ok") throw new Error(result.error);
    const ids = idsToTell(result.data);
    return result.data.map((known) => ({
      id: appId(known.app),
      label: known.name,
      hint: ids.get(appId(known.app)),
      count: known.count,
      choice: known,
    }));
  };
  const loadWindows = async (): Promise<WindowOption[]> => {
    const within: ChosenApp[] =
      onlyApp !== null
        ? [{ kind: "id", id: onlyApp }]
        : fields.apps.map(({ app }) => app);
    const result = await commands.getHistoryWindows(within);
    if (result.status !== "ok") throw new Error(result.error);
    return result.data.map((known) => ({
      id: windowId(known.window),
      label: windowName(known.window),
      hint:
        known.window.kind === "file"
          ? t("settings.history.search.file")
          : (known.app_name ?? undefined),
      icon: known.window.kind === "file" ? FILE_ICON : WINDOW_ICON,
      count: known.count,
      choice: known,
    }));
  };
  return (
    <div data-history-search="" className="px-4 flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          clearLabel={clear}
          className={wide ? "flex-[2_1_8rem]" : "flex-[2_1_14rem]"}
          inputRef={textField}
          value={fields.text}
          onChange={(text) => set({ text })}
          placeholder={t("settings.history.search.text")}
          title={t("settings.history.search.textTooltip")}
          invalid={invalid === "text"}
          icon={<Search width={14} height={14} />}
        />
        <div className="flex shrink-0 items-center gap-0.5">
          <Toggle
            active={fields.case_sensitive}
            onClick={() => set({ case_sensitive: !fields.case_sensitive })}
            title={t("settings.history.search.caseSensitive")}
          >
            <CaseSensitive width={16} height={16} />
          </Toggle>
          <Toggle
            active={fields.whole_word}
            onClick={() => set({ whole_word: !fields.whole_word })}
            title={t("settings.history.search.wholeWord")}
          >
            <WholeWord width={16} height={16} />
          </Toggle>
          <Toggle
            active={fields.regex}
            onClick={() => set({ regex: !fields.regex })}
            title={t("settings.history.search.regex")}
          >
            <Regex width={16} height={16} />
          </Toggle>
        </div>
        <Combobox
          className="flex-[1_1_7rem]"
          text={fields.app}
          onText={(app) => set({ app })}
          load={loadApps}
          chosen={fields.apps.map(({ app }) => appId(app))}
          onPick={({ choice }) =>
            onChange({ ...toggleApp(fields, choice), app: "" })
          }
          onRemoveLast={() => onChange(withoutLastApp(fields))}
          sayCount={sayCount}
          clearLabel={clear}
          label={t("settings.history.search.app")}
          title={t("settings.history.search.appTooltip")}
          invalid={invalid === "app"}
          icon={<AppWindow width={14} height={14} />}
        />
        <Dropdown
          className="flex-[1_1_9rem] min-w-0"
          compact
          ariaLabel={t("settings.history.search.profile")}
          options={[
            { value: "", label: t("settings.history.search.profileAll") },
            ...profiles.map(({ value, label }) => ({ value, label })),
          ]}
          selectedValue={valueOfChoice(fields.profile)}
          onSelect={(value) => set({ profile: choiceOfValue(value) })}
          onOpen={onProfilesOpen}
          placeholder={t("settings.history.search.profile")}
        />
        <Combobox
          className="flex-[1_1_10rem]"
          text={fields.title}
          onText={(title) => set({ title })}
          load={loadWindows}
          chosen={fields.windows.map(({ window }) => windowId(window))}
          onPick={({ choice }) =>
            onChange({ ...toggleWindow(fields, choice), title: "" })
          }
          onRemoveLast={() => onChange(withoutLastWindow(fields))}
          sayCount={sayCount}
          clearLabel={clear}
          label={t("settings.history.search.title")}
          title={t("settings.history.search.titleTooltip")}
          invalid={invalid === "title"}
          icon={<FileText width={14} height={14} />}
        />
        <div
          role="group"
          aria-label={t("settings.history.search.filters")}
          className="flex shrink-0 items-center gap-0.5"
        >
          <Toggle
            active={fields.saved}
            onClick={() => set({ saved: !fields.saved })}
            title={t("settings.history.search.filterSaved")}
          >
            <Star width={16} height={16} />
          </Toggle>
          <Toggle
            active={fields.post_processed}
            onClick={() => set({ post_processed: !fields.post_processed })}
            title={t("settings.history.search.filterPostProcessed")}
          >
            <Sparkles width={16} height={16} />
          </Toggle>
          <Toggle
            active={fields.with_instruction}
            onClick={() => set({ with_instruction: !fields.with_instruction })}
            title={t("settings.history.search.filterInstruction")}
          >
            <MessageSquareText width={16} height={16} />
          </Toggle>
        </div>
      </div>
      {fields.apps.length + fields.windows.length > 0 && (
        <ul
          aria-label={t("settings.history.search.chosen")}
          className="flex flex-wrap items-center gap-1 py-0.5"
        >
          {fields.apps.map((choice) => (
            <Mark
              key={appId(choice.app)}
              icon={APP_ICON}
              name={choice.name}
              hint={chosenIds.get(appId(choice.app)) ?? null}
              onRemove={() => onChange(toggleApp(fields, choice))}
            />
          ))}
          {fields.windows.map((choice) => (
            <Mark
              key={windowId(choice.window)}
              icon={choice.window.kind === "file" ? FILE_ICON : WINDOW_ICON}
              name={windowName(choice.window)}
              hint={choice.app_name}
              onRemove={() => onChange(toggleWindow(fields, choice))}
            />
          ))}
        </ul>
      )}
      {invalid !== null && (
        <p role="alert" className="text-xs text-error">
          {t("settings.history.search.invalidPattern")}
        </p>
      )}
    </div>
  );
};
