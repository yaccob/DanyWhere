/**
 * DanyWhere: what one step of a box holds of its own, below its line in the
 * field at that box: what it does, its text, key or prompt, the values in
 * which it differs from the workflow's defaults ("Deviate in", "Default").
 * A step holds only what differs; every change hands the whole step back.
 */
import React, { useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { ParameterView } from "@/bindings";
import { useDraft } from "@/hooks/useDraft";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { useModelStore } from "@/stores/modelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { useValueLabels } from "../profiles/scope/useValueLabels";
import {
  DEFAULTS_ROWS,
  isFieldHiddenOn,
  type DefaultsRow,
} from "./defaultsTable";
import {
  K,
  ValueControl,
  choicesOf,
  useModelLines,
  useRowText,
  type Values,
} from "./WorkflowDefaults";
import { EarlierDictations } from "./EarlierDictations";
import { PREVIEW_FIELD, PreviewModelDownload } from "./PreviewModelDownload";
import {
  actionOf,
  ownOf,
  POST_PROCESS,
  sendsPressed,
  type Step,
} from "./stepsOfExit";

const B = "settings.workflow.box";

/** The steps that post-process, and so may hold a prompt of their own. */
const WITH_PROMPT = new Set([POST_PROCESS, "post_process_with_instruction"]);
/** The choice "as the defaults' prompts". */
const DEFAULT_PROMPT = "";

const rowOf = (field: string): DefaultsRow =>
  DEFAULTS_ROWS.find((row) => row.field === field && !row.workflow) ?? {
    field,
    tab: "recording",
    kind: "page",
  };

interface Props {
  step: Step;
  /** The step's name and where it stands, for a key's capture. */
  name: string;
  captureId: (now: number) => string;
  /** Whether the step stays whatever one does: no way to take it away. */
  fixed: boolean;
  parameters: ParameterView[];
  /** The values of the layer the workflow is of. */
  values: Values;
  /** Whether earlier dictations go along where the step doesn't say. */
  earlier: boolean;
  os: OSType;
  /** Makes the change; true where it went in. */
  onChange: (step: Step) => Promise<boolean>;
  onCapturing: (capturing: boolean) => void;
  /** It was only just chosen: the field of its text has the focus, all of it
   * marked, so that what one types takes its place. */
  chosen?: boolean;
}

export const StepDetails: React.FC<Props> = ({
  step,
  name,
  captureId,
  fixed,
  parameters,
  values,
  earlier,
  os,
  onChange,
  onCapturing,
  chosen = false,
}) => {
  const textField = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!chosen) return;
    textField.current?.focus({ preventScroll: true });
    textField.current?.select();
  }, [chosen]);
  const { t, i18n } = useTranslation();
  const id = useId();
  const labels = useValueLabels();
  const rowText = useRowText();
  const settings = useSettingsStore((s) => s.settings);
  const laptop = useIsLaptop(os);
  const own = ownOf(step);
  const modelLines = useModelLines(own.selected_model ?? values.selected_model);
  const storedText = String(step.text ?? "");
  const text = useDraft(storedText, step);

  const fieldName = (field: string) => {
    const row = rowOf(field);
    return row.ownLabel
      ? t(`${K}.labels.${row.ownLabel}`)
      : labels.fieldLabel(field);
  };
  const withValues = (next: Record<string, unknown>) => {
    const { values: _old, ...rest } = step;
    return onChange(
      (Object.keys(next).length ? { ...rest, values: next } : rest) as Step,
    );
  };
  const offered = parameters.filter(
    (p) =>
      p.actions.includes(step.do) &&
      !(p.name in own) &&
      !isFieldHiddenOn(p.name, os, laptop),
  );

  const library = (settings?.post_process_prompts ?? []) as {
    id: string;
    name: string;
  }[];
  const prompt =
    typeof step.prompt_id === "string" ? step.prompt_id : DEFAULT_PROMPT;
  const known = library.some((one) => one.id === prompt);
  const promptOptions = () => [
    {
      value: DEFAULT_PROMPT,
      label: t(`${B}.defaultIs`, {
        value: labels.valueLabel(
          "post_process_prompt_order",
          values.post_process_prompt_order,
          values,
        ),
      }),
    },
    ...library.map((one) => ({ value: one.id, label: one.name })),
    ...(prompt !== DEFAULT_PROMPT && !known
      ? [{ value: prompt, label: t(`${B}.promptMissing`) }]
      : []),
  ];
  const does = t(`${B}.does.${actionOf(step)}`, { defaultValue: "" });

  return (
    <div className="space-y-2 ps-4 pb-1" data-testid="step-details">
      <p className="text-ink-2">
        {t(`${B}.ownValue`, { name, value: does })}
        {fixed && ` (${t(`${B}.always`)})`}
      </p>
      {step.do === "type_text" && (
        <input
          ref={textField}
          type="text"
          data-saves-on-blur
          aria-label={t(`${B}.text`)}
          className="w-full px-2 py-1 rounded border border-line bg-transparent"
          value={text.draft}
          onChange={(event) => text.type(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.currentTarget.blur();
          }}
          onBlur={() => {
            // What Enter stored isn't stored again as the keys go on.
            if (!text.isTyped()) return;
            const typed = text.draft;
            text.put(typed || storedText);
            if (!typed || typed === storedText) return;
            void onChange({ ...step, text: typed }).then((done) => {
              // Not stored, the field shows what is.
              if (!done) text.back();
            });
          }}
        />
      )}
      {step.do === "send_key" && !sendsPressed(step) && (
        <div className="flex flex-wrap items-center gap-2">
          <span>
            {t(`${B}.keyOf`, {
              key: formatKeyCombination(String(step.key ?? ""), os, t),
            })}
          </span>
          <AddKeyButton
            captureId={captureId}
            label={t(`${B}.changeStepKey`)}
            pressKeys={t("settings.workflow.edit.pressKeys")}
            onAdd={(key) => void onChange({ ...step, key })}
            onCapturingChange={onCapturing}
          />
        </div>
      )}
      {WITH_PROMPT.has(step.do) && (
        <div className="flex flex-wrap items-center gap-2">
          <span id={`${id}-prompt`}>{t(`${B}.prompt`)}</span>
          <Dropdown
            ariaLabelledBy={`${id}-prompt`}
            compact
            options={promptOptions()}
            selectedValue={prompt}
            onSelect={(chosen) => {
              if (chosen === prompt) return;
              const { prompt_id: _old, ...rest } = step;
              void onChange(
                (chosen === DEFAULT_PROMPT
                  ? rest
                  : { ...rest, prompt_id: chosen }) as Step,
              );
            }}
          />
        </div>
      )}
      {WITH_PROMPT.has(step.do) && (
        <EarlierDictations
          checked={
            typeof step.earlier_dictations === "boolean"
              ? step.earlier_dictations
              : earlier
          }
          onChange={(along) => {
            const { earlier_dictations: _old, ...rest } = step;
            void onChange(
              (along === earlier
                ? rest
                : { ...rest, earlier_dictations: along }) as Step,
            );
          }}
        />
      )}
      {Object.entries(own).map(([field, value]) => {
        const row = rowOf(field);
        const label = fieldName(field);
        return (
          <div key={field} className="space-y-1">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <span>
                {t(`${B}.ownValue`, {
                  name: label,
                  value: rowText(row, value, values),
                })}
              </span>
              <span className="text-ink-3">
                {t(`${B}.defaultIs`, {
                  value: rowText(row, values[field], values),
                })}
              </span>
              <Button
                variant="secondary"
                size="sm"
                aria-label={t(`${B}.backToDefaultOf`, { name: label })}
                onClick={() => {
                  const { [field]: _gone, ...rest } = own;
                  void withValues(rest);
                }}
              >
                {t(`${B}.backToDefault`)}
              </Button>
            </div>
            {row.kind !== "page" && (
              <ValueControl
                row={row}
                label={label}
                value={value}
                read={step}
                choices={choicesOf(row, values, os, modelLines, i18n.language)}
                text={(v) => rowText(row, v, values)}
                onWrite={(next) => withValues({ ...own, [field]: next })}
              />
            )}
            {field === PREVIEW_FIELD &&
              value === true &&
              (own.overlay_style ?? values.overlay_style) === "live" && (
                <PreviewModelDownload values={values} />
              )}
          </div>
        );
      })}
      {offered.length > 0 && (
        <Dropdown
          ariaLabel={t(`${B}.deviateIn`)}
          compact
          placeholder={t(`${B}.deviatePlaceholder`)}
          options={offered.map((p) => ({
            value: p.name,
            label: fieldName(p.name),
          }))}
          selectedValue={null}
          onSelect={(field) =>
            void withValues({ ...own, [field]: values[field] ?? null })
          }
        />
      )}
    </div>
  );
};
