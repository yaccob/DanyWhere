/**
 * DanyWhere: the controls of Try it's names exercise (`../firstTerms.ts`),
 * drawn in the bubble under its line, outside its live region: the answer
 * to "Is your name right?", the field for the right spelling, more terms
 * as chips, the account's name in grey, and Skip at every point.
 */
import React, { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus, X } from "lucide-react";
import type { TermsWay } from "@/bindings";
import { isComposingKeyEvent, spaceDoesNotClick } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import {
  MAX_SETUP_TERMS,
  offersAgain,
  termsIn,
  type NamesProgress,
} from "../firstTerms";

interface NameToolsProps {
  way: TermsWay;
  names: NamesProgress;
  terms: readonly string[];
  /** The account's name, offered in grey; null without one. */
  suggestion: string | null;
  onRight: () => void;
  onWrong: () => void;
  /** The right spelling, typed or the suggestion pressed. */
  onFixed: (spelling: string) => void;
  /** More terms typed or pasted (divided at commas and lines). */
  onAdd: (text: string) => void;
  onRemove: (term: string) => void;
  onAgain: () => void;
  onDone: () => void;
  onSkip: () => void;
}

/** A field that takes a term on Enter; pasted text with commas or lines
 * goes in as several. */
const TermField: React.FC<{
  label: string;
  placeholder?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  onTerms: (text: string) => void;
  button: string;
  fieldRef?: React.RefObject<HTMLInputElement>;
}> = ({
  label,
  placeholder,
  disabled,
  autoFocus,
  onTerms,
  button,
  fieldRef,
}) => {
  const id = useId();
  const own = useRef<HTMLInputElement>(null);
  const field = fieldRef ?? own;
  const [text, setText] = useState("");
  useEffect(() => {
    if (autoFocus) field.current?.focus({ preventScroll: true });
  }, [autoFocus]);
  const take = (value: string) => {
    if (termsIn(value).length === 0) return;
    onTerms(value);
    setText("");
  };
  return (
    <div className="try-names-field">
      <label htmlFor={id} className="try-names-label">
        {label}
      </label>
      <div className="try-names-row">
        <input
          ref={field}
          id={id}
          type="text"
          className="try-names-input"
          value={text}
          placeholder={placeholder}
          disabled={disabled}
          spellCheck={false}
          autoComplete="off"
          onChange={(ev) => setText(ev.target.value)}
          onKeyDown={(ev) => {
            if (isComposingKeyEvent(ev.nativeEvent)) return;
            if (ev.key === "Enter") {
              ev.preventDefault();
              take(text);
            }
          }}
          onPaste={(ev) => {
            const pasted = ev.clipboardData.getData("text");
            if (!/[,\n\r]/.test(pasted)) return;
            ev.preventDefault();
            take(`${text},${pasted}`);
          }}
        />
        <Button
          variant="outline"
          size="sm"
          disabled={disabled || termsIn(text).length === 0}
          onClick={() => take(text)}
          {...spaceDoesNotClick}
        >
          {button}
        </Button>
      </div>
    </div>
  );
};

/** The account's name in grey: it counts only once pressed. */
const Suggestion: React.FC<{ name: string; onTake: () => void }> = ({
  name,
  onTake,
}) => {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      className="try-names-suggestion"
      aria-label={t("onboarding.names.suggestion", { name })}
      onClick={onTake}
      {...spaceDoesNotClick}
    >
      <Plus aria-hidden="true" className="size-[13px] shrink-0" />
      <bdi>{name}</bdi>
    </button>
  );
};

export const NameTools: React.FC<NameToolsProps> = ({
  way,
  names,
  terms,
  suggestion,
  onRight,
  onWrong,
  onFixed,
  onAdd,
  onRemove,
  onAgain,
  onDone,
  onSkip,
}) => {
  const { t } = useTranslation();
  // DanyWhere: the keyboard's focus goes on to what comes next: the field
  // for more terms once the name is settled, and after a chip is removed
  // the chip that took its place, the one before, or the field.
  // The tenth term takes the field away and the grey name its own button:
  // the focus goes on to the first of the buttons under them.
  const moreField = useRef<HTMLInputElement>(null);
  const chipList = useRef<HTMLUListElement>(null);
  const buttonRow = useRef<HTMLDivElement>(null);
  const [refocus, setRefocus] = useState<number | "added" | null>(null);
  useEffect(() => {
    if (refocus === null) return;
    setRefocus(null);
    if (refocus === "added") {
      // A field that stays keeps it.
      if (moreField.current && document.activeElement === moreField.current)
        return;
      buttonRow.current
        ?.querySelector<HTMLButtonElement>("button")
        ?.focus({ preventScroll: true });
      return;
    }
    const removes =
      chipList.current?.querySelectorAll<HTMLButtonElement>(
        ".try-names-remove",
      ) ?? [];
    const next = removes[Math.min(refocus, removes.length - 1)];
    (next ?? moreField.current)?.focus({ preventScroll: true });
  }, [terms]);
  // The first entry may fill the list and change the bubble, which mounts
  // these tools anew without the field: a focus left on nothing goes on
  // to the first button there too.
  useEffect(() => {
    if (names.stage !== "terms" || terms.length < MAX_SETUP_TERMS) return;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    buttonRow.current
      ?.querySelector<HTMLButtonElement>("button")
      ?.focus({ preventScroll: true });
    // Only at mount: later changes go through `refocus`.
  }, []);
  const add = (text: string) => {
    setRefocus("added");
    onAdd(text);
  };
  const skip = (
    <Button
      variant="ghost"
      size="sm"
      className="try-names-skip"
      onClick={onSkip}
      {...spaceDoesNotClick}
    >
      {t("onboarding.names.skip")}
    </Button>
  );
  const offered = suggestion && !terms.includes(suggestion) ? suggestion : null;

  switch (names.stage) {
    case "say":
    case "again":
      return <div className="try-names-buttons">{skip}</div>;
    case "check":
      return (
        <div className="try-names-buttons">
          <Button
            variant="primary"
            size="sm"
            onClick={onRight}
            {...spaceDoesNotClick}
          >
            {t("onboarding.names.right")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            onClick={onWrong}
            {...spaceDoesNotClick}
          >
            {t("onboarding.names.wrong")}
          </Button>
          {skip}
        </div>
      );
    case "fix":
      return (
        <div className="try-names-tools">
          <TermField
            label={t("onboarding.names.wrong")}
            button={t("onboarding.names.add")}
            autoFocus
            onTerms={onFixed}
          />
          {offered && (
            <Suggestion name={offered} onTake={() => onFixed(offered)} />
          )}
          <div className="try-names-buttons">{skip}</div>
        </div>
      );
    case "terms": {
      const full = terms.length >= MAX_SETUP_TERMS;
      return (
        <div className="try-names-tools">
          {/* Full: the note says so in the field's place. */}
          {full ? (
            <p className="try-names-note">{t("onboarding.names.full")}</p>
          ) : (
            <TermField
              label={t("onboarding.names.more")}
              placeholder={t("onboarding.names.placeholder")}
              button={t("onboarding.names.add")}
              autoFocus
              fieldRef={moreField}
              onTerms={add}
            />
          )}
          {(terms.length > 0 || offered) && (
            <ul
              ref={chipList}
              className="try-names-chips"
              aria-label={t("onboarding.names.listLabel")}
            >
              {terms.map((term, index) => (
                <li key={term} className="try-names-chip">
                  <bdi>{term}</bdi>
                  <button
                    type="button"
                    className="try-names-remove"
                    aria-label={t("onboarding.names.remove", { term })}
                    onClick={() => {
                      setRefocus(index);
                      onRemove(term);
                    }}
                    {...spaceDoesNotClick}
                  >
                    <X aria-hidden="true" className="size-[12px]" />
                  </button>
                </li>
              ))}
              {offered && !full && (
                <li>
                  <Suggestion name={offered} onTake={() => add(offered)} />
                </li>
              )}
            </ul>
          )}
          <div ref={buttonRow} className="try-names-buttons">
            {offersAgain(way, names) && (
              <Button
                variant="outline"
                size="sm"
                onClick={onAgain}
                {...spaceDoesNotClick}
              >
                {t("onboarding.names.again")}
              </Button>
            )}
            <Button
              variant="primary"
              size="sm"
              onClick={onDone}
              {...spaceDoesNotClick}
            >
              {t("onboarding.names.done")}
            </Button>
          </div>
        </div>
      );
    }
    case "done":
    case "skipped":
      return null;
  }
};
