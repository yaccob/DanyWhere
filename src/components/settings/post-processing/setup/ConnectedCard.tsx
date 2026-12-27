import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown } from "lucide-react";
import type { SetupStatus, SignInIntent } from "@/bindings";
import { Button } from "../../../ui/Button";
import { InfoTooltip } from "../../../ui/InfoTooltip";
import { DoneMark } from "../../../shared/DoneMark";
import { ProgressLine } from "../../../shared/ProgressLine";
import { failureSentence } from "@/lib/postProcessFailure";
import { providerPages } from "@/lib/postProcessSetup/guides";
import { dollarsLabel, secondsLabel } from "@/lib/postProcessSetup/labels";
import { bytesLabel } from "@/lib/postProcessSetup/localModel";
import { localModelName } from "@/lib/postProcessSetup/localModels";
import type { ProviderBesideServer } from "@/lib/postProcessSetup/serverModel";
import { useLocalModel, useLocalModelList } from "@/stores/localModelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { ProviderBesideServerLine } from "./ServerModelCard";
import { CardLine, SetupCard } from "./SetupCard";
import {
  LocalModelStateLine,
  useLocalModelShortState,
} from "./LocalModelState";

const KEY = "settings.postProcessing.setup";

/** Ways that need nothing to disconnect: no key, no sign-in. The model on
 * this computer is deleted instead. */
const NOTHING_TO_DISCONNECT = ["own_server", "on_device", "local_model"];

/** The time now, again every `everyMs`. */
const useNow = (everyMs: number) => {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(id);
  }, [everyMs]);
  return now;
};

/** While the sample runs: a busy line and the seconds so far, and that the
 * model on this computer is loading while it does (user, 2026-12-04:
 * "dass das klarer ist, was passieren sollte und was passieren wird"). */
const SampleRunning: React.FC<{ startedAt: number }> = ({ startedAt }) => {
  const { t, i18n } = useTranslation();
  const now = useNow(500);
  const way = usePostProcessSetupStore((s) => s.status?.way);
  const local = way?.kind === "local_model";
  // The model the sample runs with: the one the setup uses.
  const activity = useLocalModel(local ? way.model : null)?.activity?.state;
  const loading = local && (activity === "loading" || activity === "preparing");
  const seconds = new Intl.NumberFormat(i18n.language).format(
    Math.max(0, Math.floor((now - startedAt) / 1000)),
  );
  return (
    <div className="space-y-1" data-sample-progress>
      <ProgressLine value={1} busy />
      <CardLine tone="quiet">
        {t(
          loading
            ? `${KEY}.sample.loadingModelFor`
            : `${KEY}.sample.runningFor`,
          { seconds },
        )}
      </CardLine>
    </div>
  );
};

/** The answer, lit up briefly when it comes, so the same sentence as last
 * time still reads as a new answer; keyed by the run, it lights up again
 * for every sample. */
const SampleAnswer: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const [fresh, setFresh] = useState(true);
  return (
    <div
      data-sample-result
      data-fresh={fresh || undefined}
      onAnimationEnd={() => setFresh(false)}
      className="-mx-1 rounded px-1 motion-safe:animate-fresh"
    >
      {children}
    </div>
  );
};

interface SampleRunProps {
  /** The provider's name, for a failure's sentence. */
  providerLabel: string;
  /** Where the sample text goes, as the reader knows it: the model on this
   * computer by its name, else the provider. */
  target: string;
  /** The id "Try it" points a screen reader at. */
  describedId: string;
}

/**
 * The sample: from the start a box "Sample, no microphone" with the text
 * that goes out and an ⓘ that says what happens; before the first sample a
 * line that nobody has to speak, then the run and what came back (user,
 * 2026-12-04, in Dev: "den Eindruck, ich muss sprechen … keinen Weg zurück
 * zu dem, wo man die Erklärung findet"; variant C of sidecar qa
 * 2026-12-04_1830_auftrag-ausprobieren-vorschlaege).
 */
const SampleRun: React.FC<SampleRunProps> = ({
  providerLabel,
  target,
  describedId,
}) => {
  const { t, i18n } = useTranslation();
  const sample = usePostProcessSetupStore((s) => s.sample);
  const providerId = usePostProcessSetupStore(
    (s) => s.status?.provider_id ?? "",
  );
  // A model on this computer by its name, not its id (sidecar qa
  // 2026-12-04_1255).
  const local = usePostProcessSetupStore(
    (s) => s.status?.way?.kind === "local_model",
  );
  const localModels = useLocalModelList(local);
  const answeredAt =
    !sample || sample.finishedAt === null
      ? ""
      : new Intl.DateTimeFormat(i18n.language, {
          hour: "numeric",
          minute: "2-digit",
        }).format(sample.finishedAt);
  return (
    <div
      className="space-y-1 rounded-md bg-wash px-3 py-2"
      aria-live="polite"
      data-sample
    >
      <div id={describedId} className="space-y-1">
        <div className="flex items-center gap-1.5">
          <p className="m-0 text-xs font-semibold uppercase tracking-wide text-ink-3">
            {t(`${KEY}.sample.title`)}
          </p>
          <InfoTooltip
            label={t(`${KEY}.sample.infoLabel`)}
            title={t(`${KEY}.sample.infoLabel`)}
            placement="below"
            text={
              <>
                <span className="block">
                  {t(`${KEY}.sample.info`, { target })}
                </span>
                {local && (
                  <span className="mt-1 block">
                    {t(`${KEY}.sample.infoLocal`)}
                  </span>
                )}
              </>
            }
          />
        </div>
        <CardLine tone="quiet">
          {t(`${KEY}.sample.input`, { text: t(`${KEY}.sample.text`) })}
        </CardLine>
        {!sample && (
          <CardLine tone="quiet">
            {t(`${KEY}.sample.idle`, { target })}
          </CardLine>
        )}
      </div>
      {sample?.phase === "running" && (
        <SampleRunning startedAt={sample.startedAt} />
      )}
      {sample?.phase === "done" && sample.result && (
        <SampleAnswer key={sample.run}>
          <CardLine>
            {t(`${KEY}.sample.result`, { text: sample.result.output })}
          </CardLine>
          <CardLine tone="quiet">
            {answeredAt} ·{" "}
            {t(`${KEY}.sample.took`, {
              seconds: secondsLabel(sample.result.millis, i18n.language),
              model: local
                ? localModelName(localModels, sample.result.model)
                : sample.result.model,
            })}
          </CardLine>
        </SampleAnswer>
      )}
      {sample?.phase === "failed" && sample.failure && (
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
  /** While a model of a DanyWhere server's own post-processes: what this
   * provider is for then (`providerBesideServer`). The card says it under
   * its title, folded or open. */
  besideServer?: ProviderBesideServer | null;
}

/**
 * DanyWhere: the setup once a way works (sidecar qa 2026-11-26_1810,
 * sketch 2): what it is connected to, a sample, where usage or credit is
 * managed, disconnecting, and the questions again. For ChatGPT the texts
 * follow OpenAI's guidelines ("Using ChatGPT plan", "Manage usage").
 * On the settings page it is folded to its title, the model and "Try it"
 * until "Change …" opens it. Under the card of a DanyWhere server's model
 * that post-processes, it also says what the provider is for then (user,
 * 2026-12-08, "92: a"); the sample, Disconnect and the rest stay the
 * provider's.
 */
export const ConnectedCard: React.FC<ConnectedCardProps> = ({
  status,
  providerLabel,
  intent,
  inert = false,
  advanced,
  collapsible,
  besideServer = null,
}) => {
  const { t, i18n } = useTranslation();
  const runSample = usePostProcessSetupStore((s) => s.runSample);
  const checkTopUp = usePostProcessSetupStore((s) => s.checkTopUp);
  const disconnect = usePostProcessSetupStore((s) => s.disconnect);
  const openQuestions = usePostProcessSetupStore((s) => s.openQuestions);
  const deleteLocalModel = usePostProcessSetupStore((s) => s.deleteLocalModel);
  const changeLocalModel = usePostProcessSetupStore((s) => s.changeLocalModel);
  const notToppedUp = usePostProcessSetupStore((s) => s.notToppedUp);
  const topUpFailure = usePostProcessSetupStore((s) => s.topUpFailure);
  const running = usePostProcessSetupStore(
    (s) => s.sample?.phase === "running",
  );
  // The sample box says what Try it does, from the start (variant C).
  const sampleId = useId();
  const way = status.way;
  const pages = providerPages(
    way?.kind === "chatgpt_plan" ? "chatgpt" : (status.provider_id ?? ""),
  );
  const name = way?.kind === "chatgpt_plan" ? "ChatGPT" : providerLabel;
  const local = way?.kind === "local_model";
  // The model on this computer the setup uses, the one its way names; a
  // blank id or one the catalog doesn't know stands for the suggested one,
  // as the backend runs it (review of feat/more-local-models, finding 3).
  const localId = way?.kind === "local_model" ? way.model : null;
  const localModel = useLocalModel(localId);
  const localName =
    way?.kind === "local_model" ? (localModel?.name ?? way.model) : "";
  // Where the sample text goes: the model on this computer, else the
  // provider (the model there may be DanyWhere's pick).
  const target = local ? localName : name;
  // What the model on this computer is doing (sidecar qa 2026-12-04_0825).
  const localState = useLocalModelShortState(local, localId);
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
      aria-describedby={sampleId}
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
  // The provider by the name the card's title has for it.
  const role = besideServer && (
    <ProviderBesideServerLine role={besideServer} provider={target} />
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
        {role}
        <SampleRun
          providerLabel={name}
          target={target}
          describedId={sampleId}
        />
      </SetupCard>
    );
  }

  return (
    <div className="space-y-3">
      <SetupCard icon={<DoneMark />} title={title} action={change || undefined}>
        {role}
        {lines.map((line, index) => (
          <CardLine key={index}>{line}</CardLine>
        ))}
        {local && (
          <LocalModelStateLine
            inert={inert}
            modelId={localId}
            onUse={(id) => void changeLocalModel(id)}
          />
        )}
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
                void deleteLocalModel(localModel?.model_id);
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
        <SampleRun
          providerLabel={name}
          target={target}
          describedId={sampleId}
        />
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
