// DanyWhere: the state the layer's workflow had before its last change,
// brought back on the page "Workflow", also after a restart
// (`danywhere_core::workflow::page::previous`). It is offered only where
// there is one; the question says what is otherwise in it than now, what
// its steps name that is gone, or why it can't come back as it was, and
// then only closes.
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type MissingPart,
  type PostProcessMode,
  type PreviousWorkflow,
  type WorkflowChanges,
} from "@/bindings";
import { useScopedState } from "@/hooks/useScopedDraft";
import { placeOfScope, type Scope } from "@/lib/profileScope";
import type { LayerName } from "@/lib/shortcutRefusal";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatDateTime } from "@/utils/dateFormat";
import { storeLayerName } from "../end-keys/keyRefLabel";
import { Button } from "../../ui/Button";

const KEY = "settings.workflow.previous";

/** The names of when a dictation is post-processed, as its buttons beside
 * the diagram have them. */
const MODE_NAMES: Record<PostProcessMode, string> = {
  never: "never",
  with_instruction_key: "withInstructionKey",
  always: "always",
};

/** What there is to bring back of `scope`'s workflow, asked again whenever
 * `read`, what the page shows of it, is another. */
export const usePreviousWorkflow = (
  scope: Scope,
  read: unknown,
): PreviousWorkflow | null => {
  const scopeKey = JSON.stringify(scope);
  const [found, setFound] = useState<{
    scopeKey: string;
    previous: PreviousWorkflow | null;
  } | null>(null);
  useEffect(() => {
    if (read === undefined) return;
    let current = true;
    commands
      .getPreviousWorkflow(JSON.parse(scopeKey))
      .then((answer) => (answer.status === "ok" ? answer.data : null))
      .catch(() => null)
      .then((previous) => {
        if (current) setFound({ scopeKey, previous });
      });
    return () => {
      current = false;
    };
  }, [scopeKey, read]);
  return found?.scopeKey === scopeKey ? found.previous : null;
};

const listOf = (items: string[], language: string): string =>
  new Intl.ListFormat(language, { type: "conjunction" }).format(items);

/** What is otherwise in the state before, one sentence each. */
export const changeLines = (
  changes: WorkflowChanges,
  os: OSType,
  language: string,
  t: T,
): string[] => {
  const line = (name: string, values?: Record<string, string>) =>
    t(`${KEY}.changes.${name}`, values);
  const lines: string[] = [];
  if (changes.follows_again) lines.push(line("follows"));
  if (changes.keys.length)
    lines.push(
      line("keys", {
        keys: listOf(
          changes.keys.map((keys) => formatKeyCombination(keys, os, t)),
          language,
        ),
      }),
    );
  if (changes.commands) lines.push(line("commands"));
  if (changes.hold_ms !== null)
    lines.push(line("holdMs", { ms: String(changes.hold_ms) }));
  if (changes.defaults) lines.push(line("defaults"));
  if (changes.mode !== null)
    lines.push(
      line("mode", {
        mode: t(
          `settings.postProcessing.mode.options.${MODE_NAMES[changes.mode]}`,
        ),
      }),
    );
  if (changes.names.length)
    lines.push(line("names", { names: listOf(changes.names, language) }));
  if (changes.otherwise) lines.push(line("otherwise"));
  return lines;
};

/** What its steps name that is gone, in one sentence. */
const missingSentence = (
  missing: MissingPart[],
  language: string,
  t: T,
): string =>
  t(`${KEY}.missing`, {
    parts: listOf(
      missing.map((part) =>
        t(`${KEY}.parts.${part.kind}`, { name: part.name ?? "" }),
      ),
      language,
    ),
  });

/** Why it can't come back as it was, by the refusal's code
 * (`stored/previous.rs`, `stored/runs.rs`). */
export const blockedSentence = (
  code: string,
  os: OSType,
  t: T,
  layerName: LayerName = storeLayerName(t),
): string => {
  const kind = code.split(":")[0];
  const rest = code.slice(kind.length + 1);
  const why = (name: string, values?: Record<string, string>) =>
    t(`${KEY}.why.${name}`, values);
  switch (kind) {
    case "key-of-shortcut": {
      // `key-of-shortcut:<binding id>:<exit>[@<profile id>]`.
      const [where, profileId] = rest.split("@");
      const binding = where.split(":")[0];
      const name = t(`settings.general.shortcut.bindings.${binding}.name`, {
        defaultValue: binding,
      });
      const profile = profileId ? layerName(profileId) : null;
      return profile
        ? why("keyOfProfileShortcut", { name, profile })
        : why("keyOfShortcut", { name });
    }
    case "previous-key-not-taken":
      return why("keyNotTaken", { keys: formatKeyCombination(rest, os, t) });
    case "previous-of-a-newer-version":
      return why("newerVersion");
    case "previous-stands-for-nothing":
      return why("shortcutsGone");
    default:
      return why("other", { code });
  }
};

/** The button beside "Starting Picture", and what it asks; nothing where
 * there is nothing to bring back. `onRestore` brings it back, once the
 * person said yes. */
export const usePreviousState = (
  scope: Scope,
  os: OSType,
  previous: PreviousWorkflow | null,
  onRestore: (previous: PreviousWorkflow) => void,
): { button: React.ReactNode; question: React.ReactNode } => {
  const { t, i18n } = useTranslation();
  // The state asked about: with another one there now, nothing is asked.
  const [asked, setAsked] = useScopedState<string | null>(
    null,
    placeOfScope(scope),
  );
  if (!previous) return { button: null, question: null };
  const open = asked === previous.id;
  const headingId = "workflow-previous-heading";
  const button = (
    <Button
      variant="secondary"
      size="sm"
      aria-expanded={open}
      onClick={() => setAsked(open ? null : previous.id)}
    >
      {t(`${KEY}.button`)}
    </Button>
  );
  if (!open) return { button, question: null };
  const { blocked, missing } = previous;
  const question = (
    <div
      className="space-y-2 text-sm"
      role="alertdialog"
      aria-labelledby={headingId}
      data-testid="workflow-previous"
    >
      <p id={headingId}>
        {t(blocked === null ? `${KEY}.ask` : `${KEY}.blocked`)}
      </p>
      {previous.at_ms !== null && (
        <p className="text-ink-2">
          {t(`${KEY}.changedAt`, {
            date: formatDateTime(
              String(Math.floor(previous.at_ms / 1000)),
              i18n.language,
            ),
          })}
        </p>
      )}
      {blocked !== null ? (
        <p className="text-error">{blockedSentence(blocked, os, t)}</p>
      ) : (
        <>
          <ul className="list-disc ps-5">
            {changeLines(previous.changes, os, i18n.language, t).map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          {missing.length > 0 && (
            <p className="text-error">
              {missingSentence(missing, i18n.language, t)}
            </p>
          )}
        </>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {blocked === null && (
          <Button
            size="sm"
            onClick={() => {
              setAsked(null);
              onRestore(previous);
            }}
          >
            {t(`${KEY}.yes`)}
          </Button>
        )}
        <Button variant="secondary" size="sm" onClick={() => setAsked(null)}>
          {t(
            blocked === null
              ? "settings.workflow.edit.cancel"
              : "settings.workflow.edit.close",
          )}
        </Button>
      </div>
    </div>
  );
  return { button, question };
};
