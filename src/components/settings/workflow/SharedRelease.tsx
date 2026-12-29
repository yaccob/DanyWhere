/**
 * DanyWhere: said at a release several boxes lead to (user, 2026-12-29: who gave
 * the one behind a box another target had changed it for eleven others, and
 * wasn't told): how many there are, that a change goes for all of them, and for
 * each box before it a button that gives that one a release of its own. Another
 * target and "Delete Box" ask there which of the two is meant (`AskedFirst`).
 */
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { boxesInWords } from "./circleNames";
import type { Shared, Ways } from "./sharedWays";
import type { WorkflowEdit } from "./workflowEdits";

const S = "settings.workflow.sharedRelease";

/** How many boxes have their button at once; a longer list hides the rest of
 * the form. */
const AT_ONCE = 6;

interface Named {
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
}

/** A button for each of the boxes `ways`, by its name; the first ones until the
 * person wants to see all. */
export const EachWay: React.FC<
  Named & {
    ways: readonly Ways[];
    children: (way: { ways: Ways; name: string }) => React.ReactNode;
  }
> = ({ ways, editing, drawn, os, children }) => {
  const { t, i18n } = useTranslation();
  const [all, setAll] = useState(false);
  const shown = all ? ways : ways.slice(0, AT_ONCE);
  const nameOf = (own: Ways) =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(
      boxesInWords(
        editing.exits.filter(({ id }) => own.includes(id)),
        drawn,
        os,
        t,
      ),
    );
  return (
    <>
      {shown.map((own) => (
        <div key={own.join()} className="space-y-2">
          {children({ ways: own, name: nameOf(own) })}
        </div>
      ))}
      {shown.length < ways.length && (
        <Button variant="secondary" size="sm" onClick={() => setAll(true)}>
          {t("settings.workflow.find.all")}
        </Button>
      )}
    </>
  );
};

export const SharedReleaseNote: React.FC<
  Named & {
    shared: Shared;
    onOwn: (edit: WorkflowEdit) => void;
  }
> = ({ shared, onOwn, ...named }) => {
  const { t } = useTranslation();
  return (
    <div className="space-y-2" data-testid="shared-release">
      <p>{t(`${S}.says`, { n: String(shared.boxes) })}</p>
      <EachWay ways={shared.ways} {...named}>
        {({ ways, name }) => (
          <Button
            variant="secondary"
            size="sm"
            className="max-w-full text-start"
            onClick={() => onOwn({ op: "own_state", ways, edit: null })}
          >
            {t(`${S}.own`, { box: name })}
          </Button>
        )}
      </EachWay>
    </div>
  );
};
