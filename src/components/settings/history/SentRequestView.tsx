// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): one request
// under "Show what was sent" (`SentLine`). It lists the request's parts
// (`requestSections`), each a row that opens to show its piece of the
// request: the opening block, the user's instructions, the known terms, the
// context, the selected text, the spoken instruction, the dictation, with
// what each holds beside its name. All rows start closed. A switch under
// them shows the request in one field per message instead, exactly as it
// went out (user, 2026-12-06: "genau das, was gesendet wurde"). A request
// whose structure isn't recognised shows that way alone, as every request
// did before.
//
// A request of the fixed form (`llm_request.rs` of danywhere-core, issue
// "the fixed schema") lists its sections by their names in the user's
// language instead: each with its data open and its rule folded away
// (`FormSectionRow`), after the opening with the general rules, folded.
import React, { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight } from "lucide-react";
import type { SentRequest, VersionStep } from "@/bindings";
import {
  characters,
  formSections,
  knownTermsCount,
  requestSections,
  textParts,
  withoutGap,
  type FormSection,
  type RequestSection,
} from "./requestSections";
import { phraseList } from "./sent";

const KEYS = "settings.history.sent";
const SECTIONS = `${KEYS}.sections`;

/** A piece of a request as it went out, word for word: its whitespace and
 * tags kept. */
const Block: React.FC<{ text: string }> = ({ text }) => (
  <pre
    dir="auto"
    className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-md bg-wash px-2 py-1 font-mono text-[11px] leading-snug text-ink-2"
  >
    {text}
  </pre>
);

/** A whole message as it went out, under its name. */
const Verbatim: React.FC<{ label: string; text: string }> = ({
  label,
  text,
}) => (
  <div className="flex flex-col gap-0.5">
    <span className="font-medium text-ink-2">{label}</span>
    <Block text={text} />
  </div>
);

/** One part of a request: its name and, beside it, what it holds; a click
 * shows its text, a piece per message the part stands in. */
export const SectionRow: React.FC<{
  name: string;
  detail: string;
  parts: readonly string[];
}> = ({ name, detail, parts }) => {
  const [open, setOpen] = useState(false);
  const textId = useId();
  return (
    <li className="flex flex-col gap-0.5">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-controls={open ? textId : undefined}
        className="flex items-center gap-1 self-start text-start hover:text-logo-primary cursor-pointer"
      >
        {open ? (
          <ChevronDown width={12} height={12} aria-hidden="true" />
        ) : (
          <ChevronRight
            width={12}
            height={12}
            aria-hidden="true"
            className="rtl:rotate-180"
          />
        )}
        <span className="font-medium text-ink-2">{name}</span>
        <span className="ms-1.5">{detail}</span>
      </button>
      {open && (
        <div id={textId} className="flex flex-col gap-1">
          {parts.map((part, index) => (
            <Block key={index} text={withoutGap(part)} />
          ))}
        </div>
      )}
    </li>
  );
};

/** The key of a section's name in the fixed form, by the name the backend
 * gave it; a name not known here shows as it went out. */
const FORM_NAMES: Record<string, string> = {
  instructions: "instructions",
  known_terms: "knownTerms",
  earlier_dictations: "earlierDictations",
  spoken_instruction: "spokenInstruction",
  text: "text",
  last_text: "lastText",
  context: "pieces",
};

/** Where a part of the text came from, in the user's language. */
export const partOrigin = (
  t: (key: string, options?: Record<string, unknown>) => string,
  spoken: boolean,
  app: string | null,
): string =>
  spoken
    ? t("settings.history.textParts.spoken")
    : app === null || app.trim() === ""
      ? t("settings.history.textParts.selected")
      : t("settings.history.textParts.selectedIn", { app });

/** The sections whose data is numbered parts: the text worked on, and the
 * disabled text pieces an instruction alone took as the text worked on
 * last. */
const IN_PARTS = new Set(["text", "last_text"]);

/** The data of a section as it went out; the sections in parts each part
 * by itself with where it came from, where it holds a selected one or
 * more than one (one spoken part shows as it went). */
const SectionData: React.FC<{ section: FormSection }> = ({ section }) => {
  const { t } = useTranslation();
  const parts = IN_PARTS.has(section.name) ? textParts(section.data) : null;
  const inParts =
    parts !== null && (parts.length > 1 || parts.some((part) => !part.spoken));
  if (parts === null || !inParts) return <Block text={section.data} />;
  return (
    <ol className="flex flex-col gap-1">
      {parts.map((part) => (
        <li key={part.number} className="flex flex-col gap-0.5">
          <span className="text-ink-3">
            {t("settings.history.textParts.part", {
              number: part.number,
              origin: partOrigin(t, part.spoken, part.from),
            })}
          </span>
          <Block text={part.text} />
        </li>
      ))}
    </ol>
  );
};

/** One section of a request of the fixed form: its name and what it holds,
 * its data open below, and its rule (with its reminder) behind a fold,
 * whose button names its section for a screen reader (`of`: the section's
 * name, with its prompt's for a prompt's instructions). */
const FormSectionRow: React.FC<{
  name: string;
  of: string;
  detail: string;
  section: FormSection;
}> = ({ name, of, detail, section }) => {
  const { t } = useTranslation();
  const [ruleOpen, setRuleOpen] = useState(false);
  const ruleId = useId();
  const rule =
    section.reminder === null
      ? section.rule
      : `${section.rule}\n\n${section.reminder}`;
  return (
    <li className="flex flex-col gap-0.5">
      <div className="flex items-center gap-1">
        <span className="font-medium text-ink-2">{name}</span>
        <span className="ms-1.5">{detail}</span>
      </div>
      <SectionData section={section} />
      <button
        type="button"
        onClick={() => setRuleOpen(!ruleOpen)}
        aria-expanded={ruleOpen}
        aria-controls={ruleOpen ? ruleId : undefined}
        aria-label={t(`${SECTIONS}.ruleOf`, { section: of })}
        className="flex items-center gap-1 self-start text-start hover:text-logo-primary cursor-pointer"
      >
        {ruleOpen ? (
          <ChevronDown width={12} height={12} aria-hidden="true" />
        ) : (
          <ChevronRight
            width={12}
            height={12}
            aria-hidden="true"
            className="rtl:rotate-180"
          />
        )}
        <span>{t(`${SECTIONS}.rule`)}</span>
      </button>
      {ruleOpen && (
        <div id={ruleId}>
          <Block text={rule} />
        </div>
      )}
    </li>
  );
};

export interface SentRequestViewProps {
  /** The request as it was recorded. */
  request: SentRequest;
  /** The step that sent it, for the names of its prompts. */
  step: VersionStep;
}

export const SentRequestView: React.FC<SentRequestViewProps> = ({
  request,
  step,
}) => {
  const { t, i18n } = useTranslation();
  const [oneField, setOneField] = useState(false);
  const sections = useMemo(() => requestSections(request), [request]);
  const form = useMemo(() => formSections(request), [request]);

  // The request as it went out: a message without a system message is the
  // whole request.
  const userLabel = request.system !== null ? "user" : "whole";
  const messages = (
    <>
      {request.system !== null && (
        <Verbatim label={t(`${KEYS}.system`)} text={request.system} />
      )}
      <Verbatim label={t(`${KEYS}.${userLabel}`)} text={request.user} />
    </>
  );
  const oneFieldSwitch = (
    <label className="flex items-center gap-2 self-start cursor-pointer">
      <input
        type="checkbox"
        className="accent-logo-primary"
        checked={oneField}
        onChange={(event) => setOneField(event.target.checked)}
      />
      {t(`${SECTIONS}.oneField`)}
    </label>
  );

  if (form !== null) {
    const prompts = (step.prompts ?? []).map((prompt) => prompt.name);
    let instructionsSeen = 0;
    /** What stands beside a section's name: the prompt's name for an
     * instructions section (they go in the profile's order), the number
     * of known terms, else its characters. */
    const formDetail = (section: FormSection): string => {
      const size = t(`${SECTIONS}.characters`, {
        count: [...section.data].length,
      });
      if (section.name === "instructions") {
        const prompt = prompts[instructionsSeen];
        instructionsSeen += 1;
        return prompt === undefined ? size : `${prompt} · ${size}`;
      }
      if (section.name === "known_terms") {
        const terms = knownTermsCount(request);
        if (terms > 0) return t(`${KEYS}.item.knownTerms`, { count: terms });
      }
      if (section.name === "earlier_dictations") {
        const earlier = request.context_entry_ids?.length ?? 0;
        if (earlier > 0) {
          return `${t(`${KEYS}.item.earlierDictations`, { count: earlier })} · ${size}`;
        }
      }
      return size;
    };
    return (
      <>
        {oneField ? (
          messages
        ) : (
          <ul className="flex flex-col gap-1">
            <SectionRow
              name={t(`${SECTIONS}.opening`)}
              detail={t(`${SECTIONS}.characters`, {
                count: [...form.opening].length,
              })}
              parts={[form.opening]}
            />
            {form.sections.map((section, index) => {
              const key = FORM_NAMES[section.name];
              const name =
                key === undefined ? section.name : t(`${SECTIONS}.${key}`);
              const prompt =
                section.name === "instructions"
                  ? prompts[
                      form.sections
                        .slice(0, index)
                        .filter((before) => before.name === "instructions")
                        .length
                    ]
                  : undefined;
              return (
                <FormSectionRow
                  key={index}
                  name={name}
                  of={prompt === undefined ? name : `${name} · ${prompt}`}
                  detail={formDetail(section)}
                  section={section}
                />
              );
            })}
          </ul>
        )}
        {oneFieldSwitch}
      </>
    );
  }
  if (sections === null) return messages;

  /** What stands beside a part's name: what it holds, counted, then its
   * characters. The known terms say how many they are. */
  const detailOf = ({ kind, parts }: RequestSection): string => {
    const size = t(`${SECTIONS}.characters`, { count: characters(parts) });
    const held: string[] = [];
    if (kind === "instructions") {
      const names = (step.prompts ?? []).map((prompt) => prompt.name);
      if (names.length > 0) held.push(phraseList(i18n.language, names));
    }
    if (kind === "context") {
      const earlier = request.context_entry_ids?.length ?? 0;
      if (earlier > 0) {
        held.push(t(`${KEYS}.item.earlierDictations`, { count: earlier }));
      }
    }
    if (kind === "knownTerms") {
      const terms = knownTermsCount(request);
      if (terms > 0) return t(`${KEYS}.item.knownTerms`, { count: terms });
    }
    return [...held, size].join(" · ");
  };

  return (
    <>
      {oneField ? (
        messages
      ) : (
        <ul className="flex flex-col gap-1">
          {sections.map((section, index) => (
            <SectionRow
              key={index}
              name={t(`${SECTIONS}.${section.kind}`)}
              detail={detailOf(section)}
              parts={section.parts}
            />
          ))}
        </ul>
      )}
      {oneFieldSwitch}
    </>
  );
};
