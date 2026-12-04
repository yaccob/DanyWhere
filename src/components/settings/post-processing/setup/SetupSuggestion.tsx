import React from "react";
import { useTranslation } from "react-i18next";
import type { SignInProvider } from "@/bindings";
import { Button } from "../../../ui/Button";
import type { Machine, Way } from "@/lib/postProcessSetup/questions";
import { memoryLabel } from "@/lib/postProcessSetup/labels";
import { offerLanguageList } from "@/lib/postProcessSetup/localModelOffer";
import type { SignInState } from "@/stores/postProcessSetupStore";
import { CardLine, SetupCard } from "./SetupCard";
import { SignInButton } from "./SignInButton";
import { GuidedKey } from "./GuidedKey";
import { LocalModelCard } from "./LocalModelCard";

const KEY = "settings.postProcessing.setup";

interface SetupSuggestionProps {
  way: Way;
  machine: Machine;
  /** The name of a provider as the provider list has it. */
  labelOf: (providerId: string) => string;
  /** In onboarding "Later" leads, so the suggestion's button doesn't look
   * like the next step. */
  prominent: boolean;
  inert?: boolean;
  /** Today's provider settings opened with a provider chosen, for a server
   * of one's own. */
  onOpenProviders?: (providerId?: string) => void;
}

/** "Set up a server of your own": today's provider settings open with the
 * custom provider chosen, as under "All providers …", so nothing counts as
 * set up before its address is entered (sidecar qa 2026-11-26_2250, D, N9).
 * Onboarding has no such settings: it says where they are. */
const OwnServer: React.FC<{
  prominent: boolean;
  inert: boolean;
  onOpenProviders?: (providerId?: string) => void;
}> = ({ prominent, inert, onOpenProviders }) => {
  const { t } = useTranslation();
  if (!onOpenProviders) {
    return <CardLine tone="quiet">{t(`${KEY}.local.ownServerLater`)}</CardLine>;
  }
  return (
    <div className="space-y-1">
      <Button
        variant={prominent ? "primary" : "outline"}
        size="md"
        disabled={inert}
        onClick={() => onOpenProviders("custom")}
      >
        {t(`${KEY}.local.ownServer`)}
      </Button>
      <CardLine tone="quiet">{t(`${KEY}.local.ownServerHint`)}</CardLine>
    </div>
  );
};

/** The provider whose sign-in the suggestion `way` offers, if any. */
export const signInOfWay = (way: Way | null): SignInProvider | null => {
  switch (way?.kind) {
    case "openrouter_free":
    case "openrouter_credit":
      return "openrouter";
    case "chatgpt_plan":
      return "chatgpt";
    default:
      return null;
  }
};

/**
 * DanyWhere: a sign-in that the suggestion doesn't offer, started by a
 * notice's "Sign in again" (sidecar qa 2026-11-26_2250, D, M6): its waiting
 * with "Open the page again" and "Cancel", or why it failed and "Try
 * again", for the way it was started for.
 */
export const PendingSignIn: React.FC<{ signIn: SignInState }> = ({
  signIn,
}) => {
  const { t } = useTranslation();
  const chatgpt = signIn.provider === "chatgpt";
  return (
    <SetupCard
      title={t(`${KEY}.signIn.title`, {
        provider: chatgpt ? "ChatGPT" : "OpenRouter",
      })}
    >
      <SignInButton
        provider={signIn.provider}
        intent={signIn.intent}
        label={t(
          chatgpt ? `${KEY}.chatgpt.continue` : `${KEY}.openrouter.connect`,
        )}
        prominent={true}
      />
    </SetupCard>
  );
};

/**
 * DanyWhere: the way the answers lead to, with its button (sidecar qa
 * 2026-11-26_1840, section 4 "Wohin die Antworten führen", and section 6).
 * OpenRouter's card asks whether there is an account; the hints for a new
 * one (qa 2026-11-26_1955 and 2026-11-29_2005_auftrag-openrouter-
 * registrierung) come with its two steps in `SignInButton`.
 */
export const SetupSuggestion: React.FC<SetupSuggestionProps> = ({
  way,
  machine,
  labelOf,
  prominent,
  inert = false,
  onOpenProviders,
}) => {
  const { t, i18n } = useTranslation();
  const memory = memoryLabel(machine.memoryBytes, i18n.language);
  const onMac = machine.platform === "macos";

  switch (way.kind) {
    case "openrouter_free":
    case "openrouter_credit": {
      const free = way.kind === "openrouter_free";
      return (
        <SetupCard
          title={t(
            free
              ? `${KEY}.openrouter.freeTitle`
              : `${KEY}.openrouter.creditTitle`,
          )}
        >
          <CardLine>
            {t(
              free
                ? `${KEY}.openrouter.freeSummary`
                : `${KEY}.openrouter.creditSummary`,
            )}
          </CardLine>
          {/* With credit no free model is used, not even before the top-up
              (sidecar qa 2026-11-26_2250, D, H1). */}
          {!free && (
            <CardLine tone="quiet">
              {t(`${KEY}.openrouter.untilCredit`)}
            </CardLine>
          )}
          {/* What a new OpenRouter user meets comes with "No, create one"
              (sidecar qa 2026-11-29_2005_auftrag-openrouter-registrierung). */}
          <SignInButton
            provider="openrouter"
            intent={free ? "free" : "credit"}
            label={t(`${KEY}.openrouter.connect`)}
            prominent={prominent}
            inert={inert}
            askForAccount={true}
          />
        </SetupCard>
      );
    }
    case "chatgpt_plan":
      return (
        <SetupCard title={t(`${KEY}.chatgpt.title`)}>
          <CardLine>{t(`${KEY}.chatgpt.body`)}</CardLine>
          {way.dataNotDescribed && (
            <CardLine tone="warning">
              {t(`${KEY}.chatgpt.dataNotDescribed`)}
            </CardLine>
          )}
          <SignInButton
            provider="chatgpt"
            label={t(`${KEY}.chatgpt.continue`)}
            prominent={prominent}
            inert={inert}
          />
          {/* OpenAI's notice before the first use of the plan. */}
          <CardLine tone="quiet">{t(`${KEY}.chatgpt.firstUse`)}</CardLine>
        </SetupCard>
      );
    case "guided_key":
      return (
        <GuidedKey
          provider={way.provider}
          providerLabel={labelOf(way.provider)}
          prominent={prominent}
          inert={inert}
        />
      );
    case "local_model":
      if (way.unavailable === null) {
        return (
          <LocalModelCard
            prominent={prominent}
            inert={inert}
            modelId={machine.localOffer?.model ?? null}
          />
        );
      }
      // No local model on this platform (Intel Macs), or a build without
      // the helper (a development build): a server of one's own instead.
      return (
        <SetupCard
          title={t(
            way.unavailable === "no_helper"
              ? `${KEY}.local.noHelperTitle`
              : `${KEY}.local.notOfferedTitle`,
          )}
        >
          <CardLine>
            {t(
              way.unavailable === "no_helper"
                ? `${KEY}.local.noHelperBody`
                : `${KEY}.local.notOfferedBody`,
            )}
          </CardLine>
          <OwnServer
            prominent={prominent}
            inert={inert}
            onOpenProviders={onOpenProviders}
          />
        </SetupCard>
      );
    case "nowhere_unavailable":
      return (
        <SetupCard title={t(`${KEY}.local.unavailableTitle`)}>
          <CardLine>
            {way.doesNotFit
              ? t(`${KEY}.local.unavailableBodyFit`)
              : way.processorTooOld
                ? t(`${KEY}.local.unavailableBodyProcessor`)
                : way.noRoom
                  ? t(`${KEY}.local.unavailableBodyDisk`)
                  : way.languages
                    ? t(`${KEY}.local.unavailableBodyLanguages`, {
                        languages: offerLanguageList(
                          way.languages,
                          i18n.language,
                        ),
                      })
                    : t(
                        onMac
                          ? `${KEY}.local.unavailableBodyMac`
                          : `${KEY}.local.unavailableBody`,
                        { memory },
                      )}
          </CardLine>
          <OwnServer
            prominent={prominent}
            inert={inert}
            onOpenProviders={onOpenProviders}
          />
        </SetupCard>
      );
  }
};
