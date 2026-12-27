import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  events,
  type Along,
  type AlongKind,
  type AlongPart,
  type Scope,
} from "@/bindings";
import { useAskedScope } from "@/hooks/useAskedScope";
import { useSettingsScope } from "@/components/settings/profiles/scope/SettingsScope";
import { hasOldParts } from "@/lib/promptFrame";
import { Alert } from "../../ui/Alert";

// DanyWhere: below a prompt's text field, one sentence that names what
// DanyWhere sends along with the prompt under the settings of the page's
// profile, each part a button that opens its words below it (the small
// version, place A of the pattern of 2026-12-16). What only a command from
// another program sends has a sentence of its own behind it. Which parts go and their
// words come from the backend's builder of the request
// (`danywhere_core::prompt_along`, the command `get_prompt_along`), never
// from a copy here; where only a dictation has a text, the words hold this
// window's placeholders in the person's language.

/** What the backend answered for `prompt` in the page's scope, asked again
 * whenever the settings, the scope, the prompt, the language or the
 * collected pieces change; `null` until it answered. */
const useAlong = (prompt: string): Along | null => {
  const { t, i18n } = useTranslation();
  const { scope, settings } = useAskedScope();
  const key = JSON.stringify(scope);
  const [along, setAlong] = useState<Along | null>(null);
  // An empty collection sends no pieces, so the sentence follows it.
  const [collected, setCollected] = useState(0);
  useEffect(() => {
    const unlisten = events.collectedContextChanged.listen(() =>
      setCollected((n) => n + 1),
    );
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);
  useEffect(() => {
    let current = true;
    void commands
      .getPromptAlong(JSON.parse(key) as Scope, prompt, {
        dictation: t(
          "settings.postProcessing.prompts.along.placeholder.dictation",
        ),
        earlier: t("settings.postProcessing.prompts.along.placeholder.earlier"),
        piece: t("settings.postProcessing.prompts.along.placeholder.piece"),
        text_piece: t(
          "settings.postProcessing.prompts.along.placeholder.text_piece",
        ),
        name: t("settings.postProcessing.prompts.along.placeholder.name"),
        app: t("settings.postProcessing.prompts.along.placeholder.app"),
        instruction: t(
          "settings.postProcessing.prompts.along.placeholder.instruction",
        ),
      })
      .then((answer) => {
        // Not worked out: no sentence rather than one of other settings.
        if (current) setAlong(answer.status === "ok" ? answer.data : null);
      });
    return () => {
      current = false;
    };
    // `t` changes with the language.
  }, [key, settings, prompt, collected, t, i18n.language]);
  return along;
};

/** The words of the sentence for each part, joined as the language joins a
 * list ("a, b and c"), each part an element of `item`. */
const joined = (
  items: React.ReactNode[],
  language: string,
): React.ReactNode[] => {
  if (items.length < 2) return items;
  let parts: { type: string; value: string }[];
  try {
    parts = new Intl.ListFormat(language, {
      style: "long",
      type: "conjunction",
    }).formatToParts(items.map((_, index) => `\u0000${index}\u0000`));
  } catch {
    parts = new Intl.ListFormat("en").formatToParts(
      items.map((_, index) => `\u0000${index}\u0000`),
    );
  }
  return parts.map((part, at) => {
    const match = /^\u0000(\d+)\u0000$/.exec(part.value);
    return match ? (
      <React.Fragment key={`item-${match[1]}`}>
        {items[Number(match[1])]}
      </React.Fragment>
    ) : (
      <React.Fragment key={`between-${at}`}>{part.value}</React.Fragment>
    );
  });
};

/** Below the instructions: the warning for a prompt with old parts, and
 * what goes along with the prompt. */
export const PromptAlong: React.FC<{ prompt: string }> = ({ prompt }) => {
  const { t, i18n } = useTranslation();
  const along = useAlong(prompt);
  const inDefaults = useSettingsScope()?.kind === "defaults";
  const [open, setOpen] = useState<AlongKind | null>(null);
  const baseId = useId();
  const parts = along?.parts ?? [];
  const opened = parts.find((part) => part.kind === open) ?? null;

  const label = (part: AlongPart) =>
    t(`settings.postProcessing.prompts.along.parts.${part.kind}`, {
      count: part.count ?? 0,
      names: part.names.join(", "),
    });
  const panelId = (kind: AlongKind) => `${baseId}-${kind}`;

  const button = (part: AlongPart) => (
    <button
      type="button"
      className={`inline cursor-pointer p-0 text-logo-primary underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline focus-visible:outline-1 focus-visible:outline-offset-1 focus-visible:outline-logo-primary rounded-sm ${
        open === part.kind ? "font-semibold decoration-solid" : ""
      }`}
      aria-expanded={open === part.kind}
      aria-controls={open === part.kind ? panelId(part.kind) : undefined}
      onClick={() => setOpen(open === part.kind ? null : part.kind)}
    >
      {label(part)}
    </button>
  );

  const byKey = parts.filter((part) => !part.only_by_command);
  const byCommand = parts.filter((part) => part.only_by_command);
  const lead = along?.own_form
    ? t("settings.postProcessing.prompts.along.leadOwnForm")
    : t("settings.postProcessing.prompts.along.lead");

  return (
    <>
      {hasOldParts(prompt) && (
        <Alert variant="warning">
          {t("settings.postProcessing.prompts.frame.legacyHint")}
        </Alert>
      )}
      {along && !along.post_processes && (
        <p className="text-xs text-ink-3">
          {inDefaults
            ? t("settings.postProcessing.prompts.along.nothingInDefaults")
            : t("settings.postProcessing.prompts.along.nothing")}
        </p>
      )}
      {along && along.post_processes && parts.length > 0 && (
        <div className="space-y-1.5">
          <p className="text-xs leading-normal text-ink-3">
            {along.command_only && (
              <>
                {inDefaults
                  ? t(
                      "settings.postProcessing.prompts.along.commandOnlyInDefaults",
                    )
                  : t("settings.postProcessing.prompts.along.commandOnly")}{" "}
              </>
            )}
            {lead} {joined(byKey.map(button), i18n.language)}
            {t("settings.postProcessing.prompts.along.end")}
            {byCommand.length > 0 && (
              <>
                {" "}
                {t("settings.postProcessing.prompts.along.alsoByCommand")}{" "}
                {joined(byCommand.map(button), i18n.language)}
                {t("settings.postProcessing.prompts.along.end")}
              </>
            )}
          </p>
          {opened && (
            <div
              id={panelId(opened.kind)}
              role="region"
              aria-label={label(opened)}
              className="rounded-md border border-line p-2 space-y-1.5"
            >
              <p className="text-xs text-ink-2">
                {t(`settings.postProcessing.prompts.along.why.${opened.kind}`)}{" "}
                {t("settings.postProcessing.prompts.along.english")}
              </p>
              <pre
                dir="ltr"
                className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded bg-wash p-2 text-start font-mono text-[11px] leading-snug"
              >
                {opened.words}
              </pre>
            </div>
          )}
        </div>
      )}
    </>
  );
};
