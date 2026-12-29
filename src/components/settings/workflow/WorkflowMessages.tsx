import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { OneOf } from "./OneOf";
import type { Message } from "./useWorkflowChanges";

/** What came of the last change, and that the diagram is still being
 * drawn; `onOneLine` above the diagram, which a second one would move: what
 * is too long is cut off, but never the message's `end`, for which what
 * stands before it makes room. */
export const Said: React.FC<{
  message: Message | null;
  drawing: boolean;
  onOneLine?: boolean;
}> = ({ message, drawing, onOneLine = false }) => {
  const { t } = useTranslation();
  const text = [message?.text, drawing && t("settings.workflow.drawing.busy")]
    .filter(Boolean)
    .join(" ");
  const end = onOneLine ? message?.end : undefined;
  const colour = message?.refused ? "text-error" : "text-ink-2";
  const list = end !== undefined && message!.text.slice(0, -end.length);
  const said =
    end !== undefined ? (
      <p
        role="status"
        data-testid="workflow-message"
        title={text}
        className={`flex min-w-0 text-sm ${colour}`}
      >
        {list && (
          <span className="min-w-0 truncate whitespace-pre">{list}</span>
        )}
        <span className="max-w-full shrink-0">
          {end + text.slice(message!.text.length)}
        </span>
      </p>
    ) : (
      <p
        role="status"
        data-testid="workflow-message"
        title={onOneLine ? text : undefined}
        className={`text-sm ${onOneLine ? "min-w-0 truncate " : ""}${colour}`}
      >
        {text}
      </p>
    );
  if (!message?.thereToo) return said;
  return (
    <div
      className={`flex items-baseline gap-x-2 ${onOneLine ? "" : "flex-wrap"}`}
    >
      {said}
      <ThereToo message={message} />
    </div>
  );
};

/** Beside what was said of a box's new key: the way to put the others on it
 * too. A line high, as the text it stands beside. */
export const ThereToo: React.FC<{ message: Message | null }> = ({
  message,
}) => {
  const { t } = useTranslation();
  if (!message?.thereToo) return null;
  return (
    <button
      type="button"
      className="shrink-0 cursor-pointer rounded text-sm font-medium text-text underline underline-offset-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
      onClick={message.thereToo}
    >
      {t("settings.workflow.onlyThisKey.thereToo")}
    </button>
  );
};

/** What the program says of the workflow as it is: one straight away,
 * several behind their number. */
const Notes: React.FC<{ notes: string[] }> = ({ notes }) => {
  const { t } = useTranslation();
  const id = useId();
  const [open, setOpen] = useState(false);
  if (notes.length === 0) return null;
  if (notes.length === 1)
    return (
      <p className="text-ink-2" data-testid="workflow-notes">
        {notes[0]}
      </p>
    );
  return (
    <div className="text-ink-2" data-testid="workflow-notes">
      <button
        type="button"
        className="cursor-pointer rounded underline decoration-dotted underline-offset-2 hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen(!open)}
      >
        {t("settings.workflow.notes.count", { count: notes.length })}
      </button>
      {open && (
        <ul id={id} className="mt-1 list-disc space-y-1 ps-5">
          {notes.map((note, i) => (
            <li key={i}>{note}</li>
          ))}
        </ul>
      )}
    </div>
  );
};

/**
 * DanyWhere: what stands between the buttons and the diagram: why the
 * workflow can't be changed, isn't the one that runs or has no key that is
 * heard (`states`), what else the program says of it (`notes`), and last
 * one line: that a click changes a box and the "+" at a circle adds an exit,
 * and in its place what came of the last change and the way to what is begun
 * and not added, so that nothing below it moves. What is about one box alone
 * stands in its field.
 */
export const WorkflowMessages: React.FC<{
  states: { text: string; wrong: boolean }[];
  notes: string[];
  /** Whether a click on the diagram opens a field. */
  clickable: boolean;
  /** What is said here, not in a field or where the change was made. */
  message: Message | null;
  /** The way to what is begun and not added (`BegunLine`). */
  begun?: React.ReactNode;
  drawing: boolean;
}> = ({ states, notes, clickable, message, begun = null, drawing }) => {
  const { t } = useTranslation();
  const says = message !== null || drawing;
  return (
    <div className="space-y-1 px-1 text-sm" data-testid="workflow-messages">
      {states.map(({ text, wrong }) => (
        <p key={text} className={wrong ? "text-error" : "text-ink-2"}>
          {text}
        </p>
      ))}
      <Notes notes={notes} />
      {(clickable || says) && (
        <OneOf shown={says || begun ? 1 : 0}>
          <p data-testid="workflow-click-hint">
            {clickable && (
              <>
                <span>{t("settings.workflow.edit.clickHint")}</span>{" "}
                <span>{t("settings.workflow.addHere.hint")}</span>
              </>
            )}
          </p>
          <div className="flex gap-3">
            {says && (
              <div className="min-w-0 flex-1">
                <Said message={message} drawing={drawing} onOneLine />
              </div>
            )}
            <div
              role="status"
              className={`min-w-0 ${says && begun ? "max-w-1/2 shrink-0" : ""}`}
            >
              {begun}
            </div>
          </div>
        </OneOf>
      )}
    </div>
  );
};
