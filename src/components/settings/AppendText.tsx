import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type AppendChoice,
  type AppendKey,
  type AppendPart,
} from "@/bindings";
import { Dropdown } from "../ui/Dropdown";
import { Input } from "../ui/Input";
import { useAccessibility } from "../../hooks/useAccessibility";
import { useOsType } from "../../hooks/useOsType";
import {
  NO_KEY,
  describeAppend,
  keySlotOptions,
  keysWithChoice,
} from "@/lib/appendText";

/** How long typing pauses before the preview follows the text. */
const PREVIEW_DELAY_MS = 250;

/**
 * DanyWhere: a stored "Append" value as its parts in their order, for a
 * collapsed shortcut row (sidecar qa 2026-12-02_2350_einstellungen-
 * struktur-vorschlaege, V2; since stage 1 of the workflows the steps of
 * its sequence). Rust splits and composes the value, as for the field;
 * null until it has answered.
 */
export const useAppendParts = (value: string): AppendPart[] | null => {
  const [parts, setParts] = useState<AppendPart[] | null>(null);

  useEffect(() => {
    let current = true;
    commands
      .splitAppendText(value)
      .then((split) => commands.composeAppendText(split.text, split.keys))
      .then((composed) => {
        if (current) setParts(composed.parts);
      })
      .catch((error) => {
        console.warn("Failed to read an Append value:", error);
      });
    return () => {
      current = false;
    };
  }, [value]);

  return parts;
};

/** The same value in words, as the field's preview says it ("Space", "New
 * line, then new line", "The ↩ key"); null until Rust has answered. */
export const useAppendWords = (value: string): string | null => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const parts = useAppendParts(value);
  return parts ? describeAppend(parts, t, os, i18n.language) : null;
};

interface AppendTextInputProps {
  /** The stored value, in the "Append" syntax (append_text.rs). */
  value: string;
  /** A new value, as composeAppendText made it. */
  onChange: (value: string) => Promise<void> | void;
  disabled?: boolean;
}

/**
 * DanyWhere: an "Append" field (append_text.rs), since 2026-11-19 one per
 * end shortcut (end_keys.rs): a text field and a selection for each key
 * press after the text, none of which can show an error. Since stage 1 of
 * the workflows (user, 2026-12-11, 271 a: "Tab, dann Enter") one more
 * selection after the last adds a key press, and "No key press" takes one
 * out. Rust splits the stored value into both and composes it again; the
 * preview in words under them says what a dictation gets. Controlled: the
 * value comes in, a changed one goes out.
 */
export const AppendTextInput: React.FC<AppendTextInputProps> = React.memo(
  ({ value, onChange, disabled = false }) => {
    const { t, i18n } = useTranslation();
    const os = useOsType();
    const { runsWithoutAccessibility: withoutAccessibility } =
      useAccessibility();
    const [offered, setOffered] = useState<AppendKey[]>([]);
    const [choice, setChoice] = useState<AppendChoice | null>(null);
    const [draft, setDraft] = useState("");
    const [parts, setParts] = useState<AppendPart[] | null>(null);
    // The value this field just gave out, so getting it back doesn't reset
    // the text field (a lone backslash may come back written as two).
    const saved = useRef<string | null>(null);

    useEffect(() => {
      let current = true;
      commands.appendKeyOptions().then((keys) => {
        if (current) setOffered(keys);
      });
      return () => {
        current = false;
      };
    }, []);

    // Follow the value, also changes from elsewhere (a profile switch,
    // another window).
    useEffect(() => {
      let current = true;
      const own = value === saved.current;
      saved.current = null;
      commands.splitAppendText(value).then((split) => {
        if (!current) return;
        setChoice(split);
        if (!own) setDraft(split.text);
      });
      return () => {
        current = false;
      };
    }, [value]);

    // The preview follows the text once typing pauses, a stored value at once.
    useEffect(() => {
      if (!choice) return;
      let current = true;
      const timer = setTimeout(
        async () => {
          const composed = await commands.composeAppendText(draft, choice.keys);
          if (current) setParts(composed.parts);
        },
        draft === choice.text ? 0 : PREVIEW_DELAY_MS,
      );
      return () => {
        current = false;
        clearTimeout(timer);
      };
    }, [draft, choice]);

    const save = async (text: string, newKeys: AppendKey[]) => {
      const composed = await commands.composeAppendText(text, newKeys);
      setParts(composed.parts);
      if (composed.value === value) return;
      saved.current = composed.value;
      await onChange(composed.value);
    };

    const keys = choice?.keys ?? [];
    // A selection per key press, and one more that adds a key press after
    // them; without Accessibility none is sent, so none can be chosen.
    const slots = keys.length === 0 ? [0] : [...keys.keys(), keys.length];

    return (
      <div className="flex w-full flex-col gap-1">
        <div className="flex w-full flex-wrap items-center gap-2">
          <Input
            data-saves-on-blur
            variant="compact"
            className="min-w-40 flex-1 font-mono"
            value={draft}
            spellCheck={false}
            autoCorrect="off"
            autoCapitalize="off"
            aria-label={t("settings.endKeys.append")}
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => choice && save(draft, choice.keys)}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
            }}
            disabled={disabled || choice === null}
          />
          {slots.map((index) => (
            <Dropdown
              key={index}
              ariaLabel={t("settings.advanced.appendText.thenKey")}
              compact
              className="w-40 shrink-0"
              options={
                choice ? keySlotOptions(offered, keys, index, t, os) : []
              }
              selectedValue={
                index < keys.length ? keys[index] : keys.length ? null : NO_KEY
              }
              placeholder={t("settings.advanced.appendText.thenKey")}
              onSelect={(option) => {
                if (choice) save(draft, keysWithChoice(keys, index, option));
              }}
              disabled={disabled || choice === null || withoutAccessibility}
            />
          ))}
        </div>
        {parts && (
          <p className="text-xs text-text/70">
            {describeAppend(parts, t, os, i18n.language)}
          </p>
        )}
        {withoutAccessibility && (
          <p className="text-xs text-text/70">
            {t("settings.advanced.appendText.noAccessibility")}
          </p>
        )}
      </div>
    );
  },
);
