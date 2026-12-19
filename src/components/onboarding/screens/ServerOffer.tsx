import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ServerOffer as Offer } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useModelStore } from "@/stores/modelStore";
import { notify } from "@/stores/noticeStore";
import { languageList } from "@/lib/constants/languages";
import { useModelSize } from "@/hooks/useModelSize";
import { Button } from "../../ui/Button";
import { OnboardingShell, ScreenHeader, ScreenMain } from "../OnboardingShell";
import {
  FAILURE_TEXT,
  callbackPage,
  providerButtonText,
} from "../../settings/application/serverSignInWords";
import { noSpeechReasonKey, serverModelFor } from "../serverWay";
import { SERVER_RECHECK_MS, useServerAccess } from "../useServerAccess";
import { SignIn } from "./SignIn";

export interface ServerOfferProps {
  /** What the box deletes (`get_server_offer`). */
  offer: Offer;
  /** The offer is over: signed in, "Later" or this computer's way. */
  onDone: () => void;
  /** How often the sign-in and the link are asked again (tests make it
   * short). */
  serverRecheckMs?: number;
}

/** Google, until the server names its providers. */
const GOOGLE = { id: "google", name: "Google" };

/** A footer button keeps its words on one line; the hint beside it takes
 * what is left and wraps instead ("Mit Google anmelden" broke in two). */
const WHOLE = "shrink-0 whitespace-nowrap";

/**
 * DanyWhere: the one-time offer to dictate on DanyWhere's server, at the
 * first start of a version with it, for an installation that dictates on
 * this computer (`danywhere_core::server_offer`; the user's 298 b, points 2
 * and 4). "Sign in with Google" takes the onboarding's way: the server's
 * kind and switch, the sign-in, then the onboarding's screen SignIn until
 * the server lets the person in. The box, off out of the box, deletes the
 * downloaded speech models once the person dictates on the server
 * (`src-tauri/src/server_model_choice.rs`). Shown once: it marks itself
 * seen when it is on screen, and Settings › Server keeps the way.
 */
export const ServerOffer: React.FC<ServerOfferProps> = ({
  offer,
  onDone,
  serverRecheckMs = SERVER_RECHECK_MS,
}) => {
  const { t, i18n } = useTranslation();
  const modelSize = useModelSize();
  const { settings, updateSetting } = useSettings();
  const [phase, setPhase] = useState<"offer" | "signIn">("offer");
  const [remove, setRemove] = useState(false);
  const [busy, setBusy] = useState(false);
  // What the offer changed, so that leaving puts it back.
  const started = useRef(false);
  const kindSet = useRef(false);
  const access = useServerAccess(true, serverRecheckMs);

  const kind = settings?.server_kind ?? "danywhere";
  const letIn =
    phase === "signIn" &&
    kind === "sharplight" &&
    access.state?.status === "connected";
  const languages = settings?.spoken_languages ?? [];
  const pick = letIn
    ? serverModelFor(
        languages,
        access.state?.text_models ?? [],
        access.state?.speech_models,
      )
    : null;
  const lacks =
    pick && !pick.model && pick.missing.length
      ? languageList(pick.missing, i18n.language)
      : null;

  // On screen: never again by itself.
  const shown = useRef(false);
  useEffect(() => {
    if (shown.current) return;
    shown.current = true;
    void Promise.resolve()
      .then(() => commands.serverOfferShown())
      .catch(() => undefined);
  }, []);

  // Let in: the server's model for the person's languages, at once, as
  // the onboarding asks for it (the backend would choose it by itself).
  const chosen = useRef(false);
  useEffect(() => {
    if (!letIn || chosen.current) return;
    chosen.current = true;
    const failed = (detail: string) =>
      notify({
        cause: "person",
        title: t("onboarding.server.modelNotChosen"),
        detail,
      });
    void Promise.resolve()
      .then(() => commands.chooseServerModel())
      .then((result) => {
        if (result.status === "error") failed(result.error);
        else if (result.data)
          useModelStore.getState().setCurrentModel(result.data);
      })
      .catch((error: unknown) => failed(String(error)));
  }, [letIn]);

  // DanyWhere (172 a): on a computer that runs no speech models the offer
  // says why, and has no way back to this computer's models.
  const noSpeechReason = noSpeechReasonKey(offer.speech_here);

  const providers = access.signIn?.providers ?? [];
  const account = access.signIn?.account ?? null;
  const provider = providers[0] ?? null;
  // The server named no way to sign in: it isn't reached.
  const unreachable = access.signIn !== null && !account && !provider;

  /** "Sign in with Google": the server's kind and switch, the box, then
   * the sign-in in the browser, unless the person is signed in already. */
  const start = async () => {
    setBusy(true);
    started.current = true;
    access.setFailure(null);
    try {
      if (kind !== "sharplight") {
        await updateSetting("server_kind", "sharplight");
        kindSet.current = true;
      }
      await updateSetting("server_enabled", true);
      await commands.removeModelsOnceOnServer(remove && offer.models > 0);
      if (!account && provider) {
        const result = await commands.startServerSignIn(
          provider.id,
          callbackPage(t),
        );
        if (result.status === "error") access.setFailure("failed");
      }
    } catch {
      access.setFailure("failed");
    }
    setBusy(false);
    access.reload();
    setPhase("signIn");
  };

  /** "Later", or this computer's way after all: the models stay, and a
   * kind the offer set goes back. The sign-in stays, for later. */
  const leave = async () => {
    if (started.current) {
      await commands.removeModelsOnceOnServer(false).catch(() => undefined);
      if (kindSet.current) await updateSetting("server_kind", "danywhere");
    }
    onDone();
  };

  if (phase === "signIn") {
    return (
      <SignIn
        access={access}
        letIn={letIn}
        lacks={lacks}
        preview={false}
        onBack={() => setPhase("offer")}
        onContinue={onDone}
        onUseComputer={noSpeechReason ? undefined : () => void leave()}
      />
    );
  }

  // No-break spaces: a line never begins or ends with "›".
  const place = [t("sidebar.areas.application"), t("sidebar.server")].join(
    "\u00a0›\u00a0",
  );
  return (
    <OnboardingShell
      left={
        <Button
          variant="ghost"
          size="lg"
          className={WHOLE}
          onClick={() => void leave()}
        >
          {t("onboarding.insertDirectly.later")}
        </Button>
      }
      hint={t("onboarding.serverOffer.laterHint", { place })}
      primary={
        <Button
          variant="primary"
          size="lg"
          className={WHOLE}
          disabled={busy || (!provider && !account)}
          onClick={() => void start()}
        >
          {providerButtonText(t, provider ?? GOOGLE)}
        </Button>
      }
    >
      <ScreenMain
        header={
          <ScreenHeader
            title={t("onboarding.serverOffer.title")}
            sub={t("onboarding.where.server.line")}
          />
        }
      >
        <div className="flex w-full flex-col gap-[12px] rounded-panel border border-line-strong px-[22px] py-[18px] text-start text-small leading-[1.45]">
          {noSpeechReason && (
            <p className="m-0 text-text text-pretty">
              {t(noSpeechReason)} {t("onboarding.serverOffer.serverOnly")}
            </p>
          )}
          <p className="m-0 text-ink-2 text-pretty">
            {t("onboarding.where.server.testers")}
          </p>
          {offer.models > 0 && (
            <label className="flex cursor-pointer items-start gap-[10px]">
              <input
                type="checkbox"
                checked={remove}
                disabled={busy}
                onChange={(event) => setRemove(event.target.checked)}
                className="mt-[3px] accent-logo-primary"
              />
              <span className="flex flex-col">
                <span className="text-text">
                  {t("onboarding.serverOffer.remove", {
                    size: modelSize(offer.size_mb),
                  })}
                </span>
                <span className="text-ink-3">
                  {t("onboarding.serverOffer.removeWhen")}
                </span>
              </span>
            </label>
          )}
          {unreachable && (
            <p className="m-0 text-warning">{t(FAILURE_TEXT.unreachable)}</p>
          )}
        </div>
      </ScreenMain>
    </OnboardingShell>
  );
};
