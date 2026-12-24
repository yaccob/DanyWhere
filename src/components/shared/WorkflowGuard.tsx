import React from "react";
import { useTranslation } from "react-i18next";
import type { FollowsNow } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { storeLayerName } from "@/components/settings/end-keys/keyRefLabel";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { T } from "@/lib/workflowDiagram/fromView";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";

const FOLLOWS = "settings.workflow.followsNow";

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

/** DanyWhere: the question before a change that replaces a workflow the
 * person changed in the diagram (`stores/workflowGuardStore.ts`): it names
 * the default settings or the profiles whose workflow goes. A profile that
 * follows the defaults' workflow with the change is named with what comes
 * from there. Cancelling leaves everything as it was. */
export const WorkflowGuard: React.FC = () => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const asked = useWorkflowGuard((state) => state.asked);
  const layerName = storeLayerName((key, options) => t(key, options));
  if (!asked) return null;
  const { layers, follows } = asked;
  const question = layers.length > 0 ? "settings.workflow.replaces" : FOLLOWS;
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
            {t(`${question}.yes`)}
          </Button>
        </>
      }
    >
      <div className="space-y-2 text-sm">
        {layers.length > 0 && (
          <>
            <p>{t("settings.workflow.replaces.ask")}</p>
            <ul className="list-disc ps-5">
              {layers.map((layer) => (
                <li key={layer}>{layerName(layer) ?? layer}</li>
              ))}
            </ul>
          </>
        )}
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
      </div>
    </Dialog>
  );
};
