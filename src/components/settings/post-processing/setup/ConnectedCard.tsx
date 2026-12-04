import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown } from "lucide-react";
import type { SetupStatus, SignInIntent } from "@/bindings";
import { Button } from "../../../ui/Button";
import { DoneMark } from "../../../shared/DoneMark";
import { failureSentence } from "@/lib/postProcessFailure";
import { providerPages } from "@/lib/postProcessSetup/guides";
import { dollarsLabel, secondsLabel } from "@/lib/postProcessSetup/labels";
import { bytesLabel } from "@/lib/postProcessSetup/localModel";
import { useLocalModelStore } from "@/stores/localModelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { CardLine, SetupCard } from "./SetupCard";
import {
  LocalModelStateLine,
  useLocalModelShortState,
} from "./LocalModelState";

const KEY = "settings.postProcessing.setup";

/** Ways that need nothing to disconnect: no key, no sign-in. The model on
 * this computer is deleted instead. */
const NOTHING_TO_DISCONNECT = ["own_server", "on_device", "local_model"];

/** The sample sentence and what the provider made of it. */
const SampleRun: React.FC<{ providerLabel: string }> = ({ providerLabel }) => {
  const { t, i18n } = useTranslation();
  const sample = usePostProcessSetupStore((s) => s.sample);
  const providerId = usePostProcessSetupStore(
    (s) => s.status?.provider_id ?? "",
  );
  if (!sample) return null;
  return (
    <div className="space-y-1 rounded-md bg-wash px-3 py-2" aria-live="polite">
      <p className="m-0 text-xs font-semibold uppercase tracking-wide text-ink-3">
        {t(`${KEY}.sample.title`)}
      </p>
      <CardLine tone="quiet">
        {t(`${KEY}.sample.spoken`, { text: t(`${KEY}.sample.text`) })}
      </CardLine>
      {sample.phase === "running" && (
        <CardLine tone="quiet">{t(`${KEY}.sample.running`)}</CardLine>
      )}
      {sample.phase === "done" && sample.result && (
        <>
          <CardLine>
            {t(`${KEY}.sample.result`, { text: sample.result.output })}
          </CardLine>
          <CardLine tone="quiet">
            {t(`${KEY}.sample.took`, {
              seconds: secondsLabel(sample.result.millis, i18n.language),
              model: sample.result.model,
            })}
          </CardLine>
        </>
      )}
      {sample.phase === "failed" && sample.failure && (
        <CardLine tone="error">
          {t(`${KEY}.sample.failed`)}{" "}
          {failureSentence(t, sample.failure, {
            id: providerId,
            label: providerLabel,
          })}
        </CardLine>
      )}
    </div>
  );
};

interface ConnectedCardProps {
  status: SetupStatus;
  /** The provider's name as the provider list has it. */
  providerLabel: string;
  /** The way the answers chose for OpenRouter (`signInIntentOf`): its free
   * models also on an account with credit, or only with credit. */
  intent: SignInIntent | null;
  inert?: boolean;
  /** Settings: today's provider, model and effort, under "Advanced". */
  advanced?: { open: boolean; onToggle: () => void };
  /** Settings: folded to one line with "Try it" and "Change …", which
   * opens the rest (sidecar qa 2026-12-02_2350, V4). `onOpen` opens it
   * when something waits for the user, such as a top-up. */
  collapsible?: { open: boolean; onToggle: () => void; onOpen: () => void };
}

/**
 * DanyWhere: the setup once a way works (sidecar qa 2026-11-26_1810,
 * sketch 2): what it is connected to, a sample, where usage or credit is
 * managed, disconnecting, and the questions again. For ChatGPT the texts
 * follow OpenAI's guidelines ("Using ChatGPT plan", "Manage usage").
 * On the settings page it is folded to its title, the model and "Try it"
 * until "Change …" opens it.
 */
export const ConnectedCard: React.FC<ConnectedCardProps> = ({
  status,
  providerLabel,
  intent,
  inert = false,
  advanced,
  collapsible,
}) => {
  const { t, i18n } = useTranslation();
  const runSample = usePostProcessSetupStore((s) => s.runSample);
  const checkTopUp = usePostProcessSetupStore((s) => s.checkTopUp);
  const disconnect = usePostProcessSetupStore((s) => s.disconnect);
  const openQuestions = usePostProcessSetupStore((s) => s.openQuestions);
  const deleteLocalModel = usePostProcessSetupStore((s) => s.deleteLocalModel);
  const localModel = useLocalModelStore((s) => s.status);
  const notToppedUp = usePostProcessSetupStore((s) => s.notToppedUp);
  const topUpFailure = usePostProcessSetupStore((s) => s.topUpFailure);
  const running = usePostProcessSetupStore(
    (s) => s.sample?.phase === "running",
  );
  const way = status.way;
  const pages = providerPages(
    way?.kind === "chatgpt_plan" ? "chatgpt" : (status.provider_id ?? ""),
  );
  const name = way?.kind === "chatgpt_plan" ? "ChatGPT" : providerLabel;
  const local = way?.kind === "local_model";
  const localName =
    way?.kind === "local_model" ? (localModel?.name ?? way.model) : "";
  // What the model on this computer is doing (sidecar qa 2026-12-04_0825).
  const localState = useLocalModelShortState(local);
  const awaitsTopUp =
    way?.kind === "openrouter" && way.free_tier && intent === "credit";
  // The free way keeps to the free models, also once the account has
  // credit (D, M1).
  const freeModels =
    way?.kind === "openrouter" && (way.free_tier || intent === "free");

  const lines: React.ReactNode[] = [];
  let manage: { label: string; url: string } | null = null;
  if (way?.kind === "chatgpt_plan") {
    lines.push(t(`${KEY}.connected.usingPlan`));
    if (way.plan) lines.push(t(`${KEY}.connected.plan`, { plan: way.plan }));
    lines.push(t(`${KEY}.connected.picksModel`));
    if (pages.usage)
      manage = { label: t(`${KEY}.connected.manageUsage`), url: pages.usage };
  } else if (way?.kind === "openrouter") {
    lines.push(
      awaitsTopUp
        ? t(`${KEY}.connected.noCreditYet`)
        : t(
            freeModels
              ? `${KEY}.connected.freeModels`
              : `${KEY}.connected.withCredit`,
          ),
    );
    if (way.limit_usd != null)
      lines.push(
        t(`${KEY}.connected.keyLimit`, {
          limit: dollarsLabel(way.limit_usd, i18n.language),
        }),
      );
    lines.push(t(`${KEY}.connected.picksModel`));
    if (pages.credit)
      manage = {
        label: t(
          awaitsTopUp ? `${KEY}.connected.topUp` : `${KEY}.connected.credit`,
        ),
        url: pages.credit,
      };
  } else if (local) {
    lines.push(t(`${KEY}.local.connectedBody`));
  } else {
    if (status.model)
      lines.push(t(`${KEY}.connected.model`, { model: status.model }));
    if (pages.usage)
      manage = { label: t(`${KEY}.connected.manageUsage`), url: pages.usage };
  }
  const canDisconnect = !NOTHING_TO_DISCONNECT.includes(way?.kind ?? "");
  // A pasted key may predate the setup: removing it takes a second click
  // (sidecar qa 2026-11-26_2250, D, N14). A sign-in is made again quickly.
  const removesKey =
    canDisconnect && way?.kind !== "chatgpt_plan" && way?.kind !== "openrouter";
  const [confirming, setConfirming] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  // Folded, a top-up waited for or a failed check would hide: open then.
  const needsAction = awaitsTopUp || notToppedUp || topUpFailure != null;
  const onOpen = collapsible?.onOpen;
  useEffect(() => {
    if (needsAction) onOpen?.();
  }, [needsAction, onOpen]);
  const open = collapsible ? collapsible.open : true;

  const title = local
    ? t(`${KEY}.local.connectedTitle`, { name: localName })
    : t(`${KEY}.connected.title`, { provider: name });
  // What the folded card says after its title: the model, or that
  // DanyWhere picks it. The model on this computer is in the title; after
  // it comes what the model is doing.
  const modelSummary =
    way?.kind === "chatgpt_plan" || way?.kind === "openrouter"
      ? t(`${KEY}.connected.picksModel`)
      : local
        ? localState
        : status.model || null;
  // While the sample runs, the button says so itself: a greyed-out "Try it"
  // and a grey line below it read as nothing happening (user, 2026-12-04;
  // sidecar qa 2026-12-04_0825).
  const tryIt = (
    <Button
      variant="secondary"
      size="sm"
      disabled={inert || running}
      aria-busy={running}
      onClick={() => void runSample()}
    >
      {running ? t(`${KEY}.sample.running`) : t(`${KEY}.connected.tryIt`)}
    </Button>
  );
  const change = collapsible && (
    <Button
      variant="ghost"
      size="sm"
      aria-expanded={collapsible.open}
      onClick={collapsible.onToggle}
      className="inline-flex items-center gap-1"
    >
      {t(`${KEY}.connected.change`)}
      <ChevronDown
        aria-hidden="true"
        className={`size-3.5 motion-safe:transition-transform ${
          collapsible.open ? "rotate-180" : ""
        }`}
      />
    </Button>
  );

  if (!open) {
    return (
      <SetupCard
        icon={<DoneMark />}
        title={
          <>
            {title}
            {modelSummary && (
              <span className="font-normal text-ink-3"> · {modelSummary}</span>
            )}
          </>
        }
        action={
          <>
            {tryIt}
            {change}
          </>
        }
      >
        <SampleRun providerLabel={name} />
      </SetupCard>
    );
  }

  return (
    <div className="space-y-3">
      <SetupCard icon={<DoneMark />} title={title} action={change || undefined}>
        {lines.map((line, index) => (
          <CardLine key={index}>{line}</CardLine>
        ))}
        {local && <LocalModelStateLine inert={inert} />}
        {notToppedUp && (
          <CardLine tone="warning">
            {t(`${KEY}.connected.notToppedUp`)}
          </CardLine>
        )}
        {topUpFailure && (
          <CardLine tone="error">
            {t(`${KEY}.connected.topUpCheckFailed`)}{" "}
            {failureSentence(t, topUpFailure, {
              id: status.provider_id ?? "",
              label: name,
            })}
          </CardLine>
        )}
        <div className="flex flex-wrap gap-2">
          {tryIt}
          {manage && (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void openUrl(manage.url)}
            >
              {manage.label}
            </Button>
          )}
          {awaitsTopUp && (
            <Button
              variant="secondary"
              size="sm"
              disabled={inert}
              onClick={() => void checkTopUp()}
            >
              {t(`${KEY}.connected.toppedUp`)}
            </Button>
          )}
          {/* Deleting the model on this computer asks once more: it
              frees several GB, and getting it back is a long download. */}
          {local && (
            <Button
              variant="danger-ghost"
              size="sm"
              disabled={inert}
              onClick={() => {
                if (!confirmingDelete) {
                  setConfirmingDelete(true);
                  return;
                }
                setConfirmingDelete(false);
                void deleteLocalModel();
              }}
              onBlur={() => setConfirmingDelete(false)}
            >
              {confirmingDelete
                ? t(`${KEY}.local.deleteModelConfirm`, {
                    size: bytesLabel(
                      localModel?.size_bytes ?? 0,
                      i18n.language,
                    ),
                  })
                : t(`${KEY}.local.deleteModel`)}
            </Button>
          )}
          {canDisconnect && (
            <Button
              variant="danger-ghost"
              size="sm"
              disabled={inert}
              onClick={() => {
                if (removesKey && !confirming) {
                  setConfirming(true);
                  return;
                }
                setConfirming(false);
                void disconnect();
              }}
              onBlur={() => setConfirming(false)}
            >
              {t(
                confirming
                  ? `${KEY}.connected.disconnectConfirm`
                  : `${KEY}.connected.disconnect`,
              )}
            </Button>
          )}
        </div>
        {way?.kind === "openrouter" && (
          <CardLine tone="quiet">
            {t(`${KEY}.connected.keyStaysAtOpenRouter`)}
          </CardLine>
        )}
        <SampleRun providerLabel={name} />
      </SetupCard>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <Button variant="ghost" size="sm" onClick={openQuestions}>
          {t(`${KEY}.connected.answerAgain`)}
        </Button>
        {advanced && (
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={advanced.open}
            onClick={advanced.onToggle}
          >
            {t(`${KEY}.connected.advanced`)}
          </Button>
        )}
      </div>
    </div>
  );
};
