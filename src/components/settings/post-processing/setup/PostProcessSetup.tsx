import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { providerName } from "@/lib/displayNames";
import { guideFor } from "@/lib/postProcessSetup/guides";
import {
  suggest,
  type Machine,
  type SetupAnswers,
} from "@/lib/postProcessSetup/questions";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  useLocalModelOffer,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { chosenLocalModel } from "@/lib/postProcessSetup/localModels";
import { localOfferOf } from "@/lib/postProcessSetup/localModelOffer";
import {
  signInActive,
  signInIntentOf,
  usePostProcessSetupStore,
} from "@/stores/postProcessSetupStore";
import {
  providerBesideServer,
  serverModelInUse,
} from "@/lib/postProcessSetup/serverModel";
import { CardLine } from "./SetupCard";
import { ConnectedCard } from "./ConnectedCard";
import { WhereTextGoes } from "../../PostProcessingSettingsApi/WhereTextGoes";
import { providerOfWay } from "@/lib/postProcessSetup/questions";
import { ServerModelCard } from "./ServerModelCard";
import { SetupQuestions } from "./SetupQuestions";
import { PendingSignIn, SetupSuggestion, signInOfWay } from "./SetupSuggestion";

const KEY = "settings.postProcessing.setup";

const EMPTY: SetupAnswers = {
  texts_may_go: null,
  subscription: null,
  next_step: null,
};

export interface PostProcessSetupProps {
  /** On the page "Post Process", or on onboarding's screen, whose footer
   * has "Later". */
  place: "settings" | "onboarding";
  /** Onboarding's debug preview: answers stay here, nothing is set up. */
  inert?: boolean;
  /** Onboarding on the server's way: whether the server lets him in yet.
   * The server post-processes then, or will once it does, so the
   * questions about free services and a subscription don't come (253 a). */
  server?: { letIn: boolean };
  /** Settings: whether today's provider settings show below. */
  providersOpen?: boolean;
  onToggleProviders?: () => void;
  /** Opens today's provider settings, with `providerId` chosen there. */
  onOpenProviders?: (providerId?: string) => void;
}

/** How many setups on the page "Post Process" are mounted. */
let settingsPagesShown = 0;

/**
 * DanyWhere: setting up post-processing with questions anyone can answer
 * (sidecar qa 2026-11-26_1840 and 2026-11-26_2250, 4.5). Until a way works,
 * the questions come one after the other with the suggestion under them;
 * once one works, the card "Connected"; "Later" puts it off to one line.
 * While a model of a DanyWhere server's own post-processes, a card above
 * all of it says so, and the questions wait behind "Set up".
 */
export const PostProcessSetup: React.FC<PostProcessSetupProps> = ({
  place,
  inert = false,
  server,
  providersOpen = false,
  onToggleProviders,
  onOpenProviders,
}) => {
  const { t } = useTranslation();
  const os = useOsType();
  const { settings } = useSettings();
  const kept = useSettingsStore((s) => s.settings?.post_process_setup);
  const settingsLoaded = useSettingsStore((s) => s.settings !== null);
  const store = usePostProcessSetupStore();
  const { hydrate, listen, loadStatus } = store;
  const stored = useSettingsStore((s) => s.settings);

  useEffect(() => {
    void listen();
  }, [listen]);

  // The status is asked again whenever the settings change, as the card
  // Instruction Shortcuts asks it: a provider chosen or completed under "All
  // providers …" while the page is open shows at once, instead of the page
  // keeping what it read when it appeared (sidecar qa 2026-12-09_1342, 1 a).
  useEffect(() => {
    void loadStatus();
  }, [loadStatus, stored]);

  useEffect(() => {
    if (settingsLoaded) hydrate(kept ?? {});
  }, [settingsLoaded, kept, hydrate]);

  // Leaving the page closes questions opened again, as "Keep the current
  // setup" does, so the next visit shows the way in use (sidecar qa
  // 2026-11-26_2250, D, N15). Checked a turn later, after StrictMode's
  // second mount.
  useEffect(() => {
    if (place !== "settings") return;
    settingsPagesShown += 1;
    return () => {
      settingsPagesShown -= 1;
      setTimeout(() => {
        const setup = usePostProcessSetupStore.getState();
        if (settingsPagesShown === 0 && setup.editing) setup.closeQuestions();
      }, 0);
    };
  }, [place]);

  const status = store.status;
  // Which local model suits this computer and the user's languages, asked
  // whenever the setup shows (sidecar qa 2026-12-04_1800, part D).
  const localOffer = localOfferOf(useLocalModelOffer(true));
  const localModel = useLocalModelStore((s) =>
    chosenLocalModel(
      s.models,
      localOffer?.model === null ? undefined : localOffer?.model,
    ),
  );
  const machine: Machine = {
    // Until the backend says how much memory there is, nothing is greyed
    // out by mistake.
    memoryBytes: status?.memory_bytes ?? Number.MAX_SAFE_INTEGER,
    platform: os === "windows" || os === "linux" ? os : "macos",
    // Until it says whether its own model can run here, none is offered:
    // the status of the model the offer suggests, else the catalog's first.
    localModel: localModel ? localModel.unavailable : undefined,
    localOffer,
  };
  const answers = store.answers ?? EMPTY;
  const providers = settings?.post_process_providers ?? [];
  const labelOf = (id: string) => {
    const provider = providers.find((p) => p.id === id);
    return provider ? providerName(provider, t) : (guideFor(id)?.service ?? id);
  };
  const onboarding = place === "onboarding";

  const ready = status?.readiness === "ready";
  // A sign-in in progress keeps the questions; a failed one doesn't (D, H2).
  const signingIn = signInActive(store.signIn);
  const showCard = ready && !store.editing && !signingIn;
  const putOff = !onboarding && store.skipped && !store.editing && !signingIn;
  // DanyWhere (user, 2026-12-08): a model of a DanyWhere server's own
  // post-processes for every profile, with or without a provider, so
  // post-processing is set up as soon as one is chosen, and its card says
  // who does it. A provider of one's own stays the way back the user may
  // allow: a ready one keeps its card below, which then says what the
  // provider is for, and without one a button opens the questions, which
  // don't stand there by themselves any more.
  const serverModel = serverModelInUse(settings);
  const serverCard = serverModel !== null && (
    <ServerModelCard modelId={serverModel} />
  );
  const serverAlone =
    serverModel !== null && !ready && !store.editing && !signingIn;
  // DanyWhere (253 a): onboarding on the server's way asks nothing while
  // the server post-processes, nor before it lets him in.
  const onServerWay = onboarding && server !== undefined;
  const serverWillDoIt =
    onServerWay &&
    !server.letIn &&
    serverModel === null &&
    !ready &&
    !signingIn;

  // DanyWhere (sidecar qa 2026-12-02_2350, V4): on the settings page the
  // card is folded to one line. It comes open when the questions were on
  // the page during this visit (it was just set up, or they were opened
  // again), so what was set up shows; and while today's provider settings
  // are open below it.
  const [cardOpen, setCardOpen] = useState(false);
  const sawQuestions = useRef(false);
  useEffect(() => {
    if (!status) return;
    if (!showCard) {
      sawQuestions.current = true;
    } else if (sawQuestions.current) {
      sawQuestions.current = false;
      setCardOpen(true);
    }
  }, [status, showCard]);
  const openCard = useCallback(() => setCardOpen(true), []);
  const cardShownOpen = cardOpen || providersOpen;
  const toggleCard = () => {
    if (!cardShownOpen) {
      setCardOpen(true);
      return;
    }
    setCardOpen(false);
    // Folding it folds the provider settings it opened too.
    if (providersOpen) onToggleProviders?.();
  };

  if (showCard && status) {
    return (
      <div className={serverCard ? "space-y-3 px-4 py-3" : "px-4 py-3"}>
        {serverCard}
        <ConnectedCard
          status={status}
          providerLabel={labelOf(status.provider_id ?? "")}
          intent={signInIntentOf(answers)}
          inert={inert}
          advanced={
            onToggleProviders
              ? { open: providersOpen, onToggle: onToggleProviders }
              : undefined
          }
          collapsible={
            onboarding
              ? undefined
              : { open: cardShownOpen, onToggle: toggleCard, onOpen: openCard }
          }
          // Under the server's card: what this provider is for then (user,
          // 2026-12-08, "92: a").
          besideServer={providerBesideServer(settings)}
        />
        {/* Whom the text goes to (`danywhere_core::words_go`). */}
        {status.provider_id && (
          <div className="mt-2">
            <WhereTextGoes providerId={status.provider_id} />
          </div>
        )}
      </div>
    );
  }

  const knowMyWay = !onboarding && onToggleProviders && (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-ink-3">
      <span>{t(`${KEY}.knowMyWay`)}</span>
      <Button
        variant="ghost"
        size="sm"
        aria-expanded={providersOpen}
        onClick={onToggleProviders}
      >
        {t(`${KEY}.allProviders`)}
      </Button>
      {ready && store.editing ? (
        <Button variant="ghost" size="sm" onClick={store.closeQuestions}>
          {t(`${KEY}.keepCurrent`)}
        </Button>
      ) : (
        !putOff &&
        !serverAlone && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => void store.putOff(inert)}
          >
            {t(`${KEY}.later`)}
          </Button>
        )
      )}
    </div>
  );

  if (serverAlone && onServerWay) {
    return <div className="px-4 py-3">{serverCard}</div>;
  }

  if (serverWillDoIt) {
    return (
      <div className="px-4 py-3">
        <CardLine>{t("onboarding.postProcessSetup.serverWaiting")}</CardLine>
      </div>
    );
  }

  if (serverAlone) {
    return (
      <div className="space-y-3 px-4 py-3">
        {serverCard}
        <div className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <CardLine>{t(`${KEY}.server.noProvider`)}</CardLine>
            {/* Offered, not asked for: post-processing is set up. (In
                onboarding, secondary's grey fill reads as disabled.) */}
            <Button
              variant={onboarding ? "outline" : "secondary"}
              size="sm"
              onClick={store.openQuestions}
            >
              {t(`${KEY}.setUp`)}
            </Button>
          </div>
          {knowMyWay}
        </div>
      </div>
    );
  }

  if (putOff) {
    return (
      <div className="space-y-2 px-4 py-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <CardLine>{t(`${KEY}.notSetUp`)}</CardLine>
          <Button variant="primary" size="sm" onClick={store.openQuestions}>
            {t(`${KEY}.setUp`)}
          </Button>
        </div>
        {knowMyWay}
      </div>
    );
  }

  const way = suggest(answers, machine);
  // A sign-in the suggestion doesn't offer, e.g. from a notice's "Sign in
  // again", shows its waiting on its own (D, M6).
  const pending =
    store.signIn && signInOfWay(way) !== store.signIn.provider
      ? store.signIn
      : null;
  return (
    <div className="space-y-4 px-4 py-3 text-start">
      {serverCard}
      {/* Not a CardLine: its m-0 would cancel the gap of space-y-4 below
          it (Tailwind 4 puts space-y in :where()). */}
      {!onboarding && (
        <p className="text-sm text-pretty text-ink-3">{t(`${KEY}.intro`)}</p>
      )}
      {pending && <PendingSignIn signIn={pending} />}
      <SetupQuestions
        answers={answers}
        machine={machine}
        onAnswer={(next) => store.answer(next, machine, inert)}
      />
      {way && (
        <SetupSuggestion
          way={way}
          machine={machine}
          labelOf={labelOf}
          prominent={!onboarding}
          inert={inert}
          onOpenProviders={onboarding ? undefined : onOpenProviders}
        />
      )}
      {/* Whom the suggested provider sends the text to. */}
      {way && providerOfWay(way) && (
        <WhereTextGoes providerId={providerOfWay(way)!} />
      )}
      {knowMyWay}
    </div>
  );
};
