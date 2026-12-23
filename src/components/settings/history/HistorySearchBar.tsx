// DanyWhere: the search fields above History (`history_search.rs`): the
// text, the app it was dictated in, its window's title (or a transcribed
// file's name), and the toggles for regular expressions, case and whole
// words; since V5 (2026-12-03) also the filters ★, ✨ and "with an
// instruction", which the backend applies too. The app and the title are two
// fields since sidecar qa 2026-12-08_1554 (part D): each looks at its own
// part, and nothing at the line "App – Title" as a whole. Beside the app
// stands the choice "Profile" (`profileChoice.ts`), which narrows with the
// fields and the filters.
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  AppWindow,
  CaseSensitive,
  FileText,
  MessageSquareText,
  Regex,
  Search,
  Sparkles,
  Star,
  WholeWord,
  X,
} from "lucide-react";
import {
  splitHighlights,
  type PatternField,
  type SearchFields,
} from "./historySearch";
import { Dropdown } from "../../ui/Dropdown";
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

const Field: React.FC<{
  value: string;
  onChange: (value: string) => void;
  placeholder: string;
  title: string;
  invalid: boolean;
  icon: React.ReactNode;
  className?: string;
  inputRef?: React.Ref<HTMLInputElement>;
}> = ({
  value,
  onChange,
  placeholder,
  title,
  invalid,
  icon,
  className,
  inputRef,
}) => {
  const { t } = useTranslation();
  return (
    // Never narrower than its placeholder, which the line of no height before
    // the field measures: the row breaks instead.
    <div
      data-room-for={placeholder}
      className={`relative grid min-w-min items-center before:invisible before:col-start-1 before:row-start-1 before:h-0 before:whitespace-pre before:border-x before:ps-7 before:pe-2.5 before:text-sm before:content-[attr(data-room-for)] ${className ?? ""}`}
    >
      <span className="absolute start-2 text-ink-3 pointer-events-none">
        {icon}
      </span>
      <input
        ref={inputRef}
        data-not-a-draft
        type="text"
        // The wrapper gives the width, not the field's twenty letters.
        size={1}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && value.length > 0) {
            event.preventDefault();
            onChange("");
          }
        }}
        placeholder={placeholder}
        title={title}
        aria-label={placeholder}
        aria-invalid={invalid || undefined}
        spellCheck={false}
        autoComplete="off"
        className={`col-start-1 row-start-1 w-full min-w-0 ps-7 ${value.length > 0 ? "pe-7" : "pe-2"} py-1.5 text-sm bg-wash border rounded-md transition-colors focus:outline-none ${
          invalid
            ? "border-error focus:border-error"
            : "border-line-strong hover:border-logo-primary focus:border-logo-primary"
        }`}
      />
      {value.length > 0 && (
        <button
          type="button"
          onClick={() => onChange("")}
          title={t("settings.history.search.clear")}
          aria-label={t("settings.history.search.clear")}
          className="absolute end-1.5 p-0.5 rounded text-ink-3 hover:text-logo-primary cursor-pointer"
        >
          <X width={14} height={14} />
        </button>
      )}
    </div>
  );
};

/** The search fields; `invalid` marks the field whose regular expression
 * doesn't compile. `profiles`: the choice "Profile"'s entries after "All
 * profiles"; `onProfilesOpen`: its list opens, so the profiles History
 * knows are read again. `asked`: the place the window was asked for; each
 * asking for the search puts the cursor into the text's field and marks what
 * is in it. `wide`: the form with the entry beside the list, whose fields
 * share one line where the language leaves room. */
export const HistorySearchBar: React.FC<{
  fields: SearchFields;
  onChange: (fields: SearchFields) => void;
  invalid: PatternField | null;
  profiles: ProfileOption[];
  onProfilesOpen?: () => void;
  asked?: { search?: true };
  wide?: boolean;
}> = ({
  fields,
  onChange,
  invalid,
  profiles,
  onProfilesOpen,
  asked,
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
  return (
    <div className="px-4 flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        <Field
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
        <Field
          className="flex-[1_1_7rem]"
          value={fields.app}
          onChange={(app) => set({ app })}
          placeholder={t("settings.history.search.app")}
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
        <Field
          className="flex-[1_1_10rem]"
          value={fields.title}
          onChange={(title) => set({ title })}
          placeholder={t("settings.history.search.title")}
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
      {invalid !== null && (
        <p role="alert" className="text-xs text-error">
          {t("settings.history.search.invalidPattern")}
        </p>
      )}
    </div>
  );
};

/** `text` with the parts in `ranges` highlighted. A match gets no
 * horizontal padding or shadow: WebKit paints either over the letter before
 * a match that starts mid-word. `box-decoration-clone` rounds each line of a
 * match that wraps. */
export const Highlighted: React.FC<{
  text: string;
  ranges: [number, number][];
}> = ({ text, ranges }) => {
  if (ranges.length === 0) return <>{text}</>;
  return (
    <>
      {splitHighlights(text, ranges).map((part, index) =>
        part.mark ? (
          <mark
            key={index}
            className="bg-search-match text-search-match-text rounded-sm box-decoration-clone"
          >
            {part.text}
          </mark>
        ) : (
          <React.Fragment key={index}>{part.text}</React.Fragment>
        ),
      )}
    </>
  );
};
