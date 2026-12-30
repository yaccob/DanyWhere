import React from "react";
import { useTranslation } from "react-i18next";
import type { FollowsNow, OtherBoxes } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { storeLayerName } from "@/components/settings/end-keys/keyRefLabel";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";

const FOLLOWS = "settings.workflow.followsNow";
const REPLACES = "settings.workflow.replaces";
const KEYS = "settings.workflow.onlyThisKey.inProfiles";
const BOXES = "settings.workflow.changesBoxes";

/** What comes from the defaults' workflow with `follows`, one sentence
 * each. */
const comesFromThere = (
  { changes, hold_ms }: FollowsNow,
  os: OSType,
  language: string,
  t: T,
): string[] => {
  const line = (name: string, values?: Record<string, string>) =>
    t(`${FOLLOWS}.changes.${name}`, values);
  const lines: string[] = [];
  if (changes.hold_ms !== null)
    lines.push(
      line("holdMs", { ms: String(changes.hold_ms), was: String(hold_ms) }),
    );
  if (changes.keys.length > 0)
    lines.push(
      line("keys", {
        keys: new Intl.ListFormat(language, { type: "conjunction" }).format(
          changes.keys.map((keys) => formatKeyCombination(keys, os, t)),
        ),
      }),
    );
  if (changes.commands) lines.push(line("commands"));
  if (changes.defaults) lines.push(line("defaults"));
  if (changes.otherwise) lines.push(line("otherwise"));
  return lines;
};

/** How many boxes of a workflow a change changes, adds and takes away. */
const boxesInWords = (boxes: OtherBoxes, t: T): string =>
  (["changed", "added", "gone"] as const)
    .filter((what) => boxes[what] > 0)
    .map((what) =>
      t(`${BOXES}.${what}`, {
        boxes: t("settings.workflow.stand.boxes", { count: boxes[what] }),
      }),
    )
    .join(t("settings.workflow.steps.separator"));

/** DanyWhere: the question before a change that replaces a workflow the
 * person changed in the diagram (`stores/workflowGuardStore.ts`): it names
 * the default settings or the profiles whose workflow goes. A profile that
 * follows the defaults' workflow with the change is named with what comes
 * from there, one whose own workflow gets a box's new key by its name, and a
 * workflow in which the change changes boxes with how many.
 * Cancelling leaves everything as it was. */
export const WorkflowGuard: React.FC = () => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const asked = useWorkflowGuard((state) => state.asked);
  const layerName = storeLayerName((key, options) => t(key, options));
  if (!asked) return null;
  const { layers, follows, keys, boxes } = asked;
  const question =
    layers.length > 0
      ? REPLACES
      : follows.length > 0
        ? FOLLOWS
        : keys.length > 0
          ? KEYS
          : BOXES;
  const named = (ask: string, ids: string[]) =>
    ids.length > 0 && (
      <>
        <p>{t(ask)}</p>
        <ul className="list-disc ps-5">
          {ids.map((id) => (
            <li key={id}>{layerName(id) ?? id}</li>
          ))}
        </ul>
      </>
    );
  return (
    <Dialog
      open
      title={t(`${question}.title`)}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) asked.answer(false);
      }}
      contentFades={false}
      footer={
        <>
          <Button
            variant="secondary"
            size="md"
            onClick={() => asked.answer(false)}
          >
            {t("settings.workflow.edit.cancel")}
          </Button>
          <Button
            variant="primary"
            size="md"
            onClick={() => asked.answer(true)}
          >
            {t(
              question === KEYS
                ? "settings.workflow.onlyThisKey.thereToo"
                : `${question}.yes`,
            )}
          </Button>
        </>
      }
    >
      <div className="space-y-2 text-sm">
        {named(`${REPLACES}.ask`, layers)}
        {follows.map((one) => (
          <React.Fragment key={one.profile}>
            <p>
              {t(`${FOLLOWS}.ask`, {
                profile: layerName(one.profile) ?? one.profile,
              })}
            </p>
            <ul className="list-disc ps-5">
              {comesFromThere(one, os, i18n.language, t).map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          </React.Fragment>
        ))}
        {named(`${KEYS}.ask`, keys)}
        {boxes.length > 0 && (
          <>
            <p>{t(`${BOXES}.ask`)}</p>
            <ul className="list-disc ps-5">
              {boxes.map((one) => (
                <li key={one.layer}>
                  {layerName(one.layer) ?? one.layer}
                  <p className="text-ink-2">{boxesInWords(one, t)}</p>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </Dialog>
  );
};
