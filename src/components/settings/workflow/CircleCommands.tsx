import React, { useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight } from "lucide-react";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { Button } from "../../ui/Button";
import { noCommandEnds } from "./circleFacts";
import { commandsOf, CommandRows } from "./CommandRows";
import { NewCommandField, type NewExitProps } from "./NewCommandField";
import { useNewExitName } from "./newExitDrafts";
import type { LacksAt } from "./notRunning";
import { COMMANDS } from "./workflowEdits";

/** A closed row of the field that opens what stands below it. */
const Row: React.FC<{
  title: string;
  /** What it is good for, read before one opens it. */
  why?: string;
  open: boolean;
  onOpen: (open: boolean) => void;
  testId: string;
  children: React.ReactNode;
}> = ({ title, why, open, onOpen, testId, children }) => {
  const id = useId();
  const row = useRef<HTMLDivElement>(null);
  // It stands at the field's end, so what it opens may lie below its edge.
  const was = useRef(open);
  useEffect(() => {
    if (open && !was.current) row.current?.scrollIntoView({ block: "nearest" });
    was.current = open;
  }, [open]);
  return (
    <div
      ref={row}
      data-testid={testId}
      className="space-y-2 border-t border-line pt-2 first:border-t-0 first:pt-0"
    >
      <button
        type="button"
        aria-expanded={open}
        aria-describedby={why ? id : undefined}
        onClick={() => onOpen(!open)}
        className="flex w-full cursor-pointer items-center gap-1 rounded text-start font-semibold focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
      >
        <ChevronRight
          className={`size-4 shrink-0 ${open ? "rotate-90" : "rtl:rotate-180"}`}
          aria-hidden="true"
        />
        <span className="min-w-0">{title}</span>
      </button>
      {why && (
        <p id={id} className="text-ink-2">
          {why}
        </p>
      )}
      {open && children}
    </div>
  );
};

/** The rows of a circle's field that can be open. */
export type CommandRow = "here" | "elsewhere";

/**
 * DanyWhere: the commands from outside at a circle, which the diagram
 * doesn't draw (user's decision): the last row of its field, closed, with a
 * sentence on what they are good for, or, where a recording runs that none
 * of them ends, on that (`noCommandEnds`); opened, each command with where it
 * leads and its removal, and one to add. Those of circles the picture
 * doesn't show stand in rest's field, in a row of their own.
 */
export const CircleCommands: React.FC<
  Omit<NewExitProps, "onAdded" | "onClose"> & {
    open: readonly CommandRow[];
    onOpen: (open: CommandRow[]) => void;
    /** What a command lacks to run (`lacksIn`). */
    lacksAt: LacksAt;
  }
> = ({ open, onOpen, lacksAt, ...props }) => {
  const { t } = useTranslation();
  const { circle, drawn, editing, scope, onEdit } = props;
  // The row closed and opened again, the form is there again.
  const [adding, setAdding] = useScopedDraft(
    `${useNewExitName("command")}/open`,
    false,
  );
  const all = commandsOf(editing);
  const here = all.filter((exit) => circle.circles.includes(exit.from));
  const drawnCircles = new Set(drawn.states.flatMap((state) => state.circles));
  const elsewhere =
    circle.number === 0
      ? all.filter((exit) => !drawnCircles.has(exit.from))
      : [];
  const row = (name: CommandRow) => ({
    open: open.includes(name),
    onOpen: (now: boolean) =>
      onOpen([...open.filter((one) => one !== name), ...(now ? [name] : [])]),
  });
  return (
    <>
      <Row
        title={t("settings.workflow.edit.commandsCount", {
          n: String(here.length),
        })}
        why={t(
          noCommandEnds(editing, circle, (exit) => lacksAt(exit, circle))
            ? "settings.workflow.edit.commandsDontEnd"
            : "settings.workflow.edit.commandsWhy",
        )}
        testId="workflow-commands"
        {...row("here")}
      >
        {here.length === 0 ? (
          <p className="text-ink-2">
            {t("settings.workflow.edit.noCommandsHere")}
          </p>
        ) : (
          <>
            <p className="text-ink-2">
              {t("settings.workflow.edit.commandsHow")}
            </p>
            <CommandRows
              {...{ editing, drawn, scope, onEdit, circle, lacksAt }}
              exits={here}
            />
          </>
        )}
        {adding ? (
          <NewCommandField
            {...props}
            onAdded={() => {}}
            onClose={() => setAdding(false)}
          />
        ) : (
          // The same command twice in a circle is refused.
          COMMANDS.some((name) => here.every((exit) => exit.keys !== name)) && (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setAdding(true)}
            >
              {t("settings.workflow.edit.addCommand")}
            </Button>
          )
        )}
      </Row>
      {elsewhere.length > 0 && (
        <Row
          title={t("settings.workflow.edit.commandsElsewhere", {
            n: String(elsewhere.length),
          })}
          testId="workflow-commands-elsewhere"
          {...row("elsewhere")}
        >
          <CommandRows
            {...{ editing, drawn, scope, onEdit, lacksAt }}
            exits={elsewhere}
            named
          />
        </Row>
      )}
    </>
  );
};
