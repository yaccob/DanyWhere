import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, ExternalLink } from "lucide-react";
import { commands } from "@/bindings";
import { Button } from "../../ui/Button";
import { OnboardingShell, ScreenHeader, ScreenMain } from "../OnboardingShell";
import {
  FAILURE_TEXT,
  SIGN_IN,
  callbackPage,
  providerButtonText,
  providerName,
} from "../../settings/application/serverSignInWords";
import { consoleSite } from "../serverWay";
import type { ServerAccess } from "../useServerAccess";

interface SignInProps {
  /** Its place in the onboarding; none in the offer after an update
   * (`ServerOffer.tsx`). */
  progress?: { index: number; count: number };
  access: ServerAccess;
  /** The server lets him in: its link is open. */
  letIn: boolean;
  /** Let in, the server writes none of these languages (names, in a list
   * already); null when it writes them all. */
  lacks: string | null;
  /** Debug preview: nothing is started or changed. */
  preview: boolean;
  onBack: () => void;
  onContinue: () => void;
  /** Go this computer's way instead: its speech model step. None where no
   * speech model runs here (172 a): there is no such way. */
  onUseComputer?: () => void;
}

/**
 * DanyWhere: signing in to DanyWhere's server in the onboarding, in place of
 * the speech model step on the server's way (sidecar qa
 * 2026-12-11_1340_onboarding-mit-server-skizze, screens 2, 3 and 3b): the
 * same sign-in as on the page Server, without its field for a key. Signed in
 * but not let in yet (231 b), it says what to do and lets him go on
 * meanwhile; the app asks the server again by itself, so the screen turns
 * into "You're in" without a click.
 */
export const SignIn: React.FC<SignInProps> = ({
  progress,
  access,
  letIn,
  lacks,
  preview,
  onBack,
  onContinue,
  onUseComputer,
}) => {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const { signIn, failure, setFailure, reload } = access;

  const providers = signIn?.providers ?? [];
  const account = signIn?.account ?? null;
  const waiting = signIn?.in_progress ?? null;
  // What just happened says more than the standing state.
  const said = failure ?? signIn?.problem ?? null;
  const almost = account !== null && !letIn && said === "not_unlocked";
  // A key pasted on the page Server lets him in without an account.
  const inside = letIn;

  // DanyWhere: on "Almost there" the system says once that DanyWhere tells
  // him there, so that macOS asks now whether it may notify, not at the
  // unlock (finding 3 of the sidecar's
  // qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md).
  const announced = useRef(false);
  useEffect(() => {
    if (preview || !almost || announced.current) return;
    announced.current = true;
    void Promise.resolve()
      .then(() => commands.announceServerNotifications())
      .catch(() => undefined);
  }, [preview, almost]);
  const site = signIn?.console ? consoleSite(signIn.console) : null;

  /** Runs `action` unless this is a preview, then asks again; an action
   * that fails says so. */
  const act = async (
    action: () => Promise<{ status: "ok" | "error" } | void>,
  ) => {
    if (preview) return;
    setBusy(true);
    setFailure(null);
    try {
      const result = await action();
      if (result && result.status === "error") setFailure("failed");
    } catch {
      setFailure("failed");
    }
    setBusy(false);
    reload();
  };

  const accountLine = account && (
    <div className="flex flex-wrap items-center justify-center gap-x-3 gap-y-2 text-small">
      <span className="min-w-0" data-server-account>
        {account.email
          ? t(`${SIGN_IN}.signedIn`, {
              email: account.email,
              provider: providerName(providers, account.provider),
            })
          : t(`${SIGN_IN}.signedInNoEmail`, {
              provider: providerName(providers, account.provider),
            })}
      </span>
      <Button
        variant="secondary"
        size="sm"
        disabled={busy}
        onClick={() => void act(() => commands.signOutOfServer())}
      >
        {t(`${SIGN_IN}.signOut`)}
      </Button>
    </div>
  );

  const useComputer = onUseComputer ? (
    <Button variant="outline" size="lg" onClick={onUseComputer}>
      {t("onboarding.signIn.useComputer")}
    </Button>
  ) : (
    ""
  );

  /* ---------- let in: "You're in" ---------- */
  if (inside) {
    return (
      <OnboardingShell
        progress={progress}
        onBack={onBack}
        hint={lacks ? useComputer : ""}
        primary={
          <Button variant="primary" size="lg" onClick={onContinue}>
            {t("onboarding.shell.continue")}
          </Button>
        }
      >
        <ScreenMain
          header={<ScreenHeader title={t("onboarding.signIn.in.title")} />}
        >
          <div className="flex flex-col items-center gap-[16px]">
            {accountLine}
            {lacks ? (
              <p className="m-0 text-warning">
                {t("onboarding.where.server.missing", { languages: lacks })}
              </p>
            ) : (
              <p className="m-0 flex items-center gap-[8px] text-ink-2">
                <Check
                  aria-hidden="true"
                  className="size-[18px] shrink-0 text-moss"
                  strokeWidth={2.5}
                />
                {t("onboarding.signIn.in.line")}
              </p>
            )}
          </div>
        </ScreenMain>
      </OnboardingShell>
    );
  }

  /* ---------- signed in, not let in yet: "Almost there" ---------- */
  if (almost) {
    return (
      <OnboardingShell
        progress={progress}
        onBack={onBack}
        hint={useComputer}
        primary={
          <Button variant="primary" size="lg" onClick={onContinue}>
            {t("onboarding.signIn.continueMeanwhile")}
          </Button>
        }
      >
        <ScreenMain
          header={<ScreenHeader title={t("onboarding.signIn.almost.title")} />}
        >
          <div className="flex flex-col items-center gap-[14px]">
            {accountLine}
            <div
              className="w-full rounded-panel border border-line-strong bg-background px-5 py-4 text-start text-small"
              aria-live="polite"
            >
              <p className="m-0">
                <b>{t("onboarding.signIn.almost.byHand")}</b>{" "}
                {t("onboarding.signIn.almost.until")}
              </p>
              {/* DanyWhere (user, 2026-12-15, "381: a"): an invited person
                  gets here with another account than the invited one. The
                  server only says "not unlocked", so this goes to everyone,
                  before the steps that are not for them. */}
              <p className="mt-[8px] mb-0">
                {t("onboarding.signIn.almost.invited", {
                  provider: providerName(providers, account.provider),
                })}
              </p>
              {site && (
                <div className="mt-[12px] flex flex-col items-start gap-[8px]">
                  <p className="m-0">
                    <b>1.</b>{" "}
                    {t("onboarding.signIn.almost.console", {
                      site,
                      provider: providerName(providers, account.provider),
                    })}
                  </p>
                  <Button
                    variant="secondary"
                    size="sm"
                    className="inline-flex items-center gap-[6px]"
                    onClick={() => void openUrl(signIn!.console!)}
                  >
                    <ExternalLink aria-hidden="true" className="size-[14px]" />
                    {t("onboarding.signIn.almost.open", { site })}
                  </Button>
                </div>
              )}
              <p className="mt-[12px] mb-0">
                {site && <b>2. </b>}
                {t("onboarding.signIn.almost.wait")}
              </p>
            </div>
            <p className="m-0 text-small text-ink-3">
              {t("onboarding.signIn.almost.meanwhile")}
            </p>
          </div>
        </ScreenMain>
      </OnboardingShell>
    );
  }

  /* ---------- signing in ---------- */
  const failureLine = said && said !== "not_unlocked" && (
    <p
      className={`m-0 text-small ${said === "cancelled" ? "text-ink-3" : "text-warning"}`}
      data-server-sign-in-failure={said}
    >
      {t(FAILURE_TEXT[said])}
    </p>
  );
  // The server named no way to sign in: it isn't reached.
  const unreachable =
    signIn !== null && account === null && !waiting && !providers.length;

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      hint={account ? "" : t("onboarding.signIn.first")}
      primary={
        <Button
          variant="primary"
          size="lg"
          disabled={account === null}
          onClick={onContinue}
        >
          {t("onboarding.shell.continue")}
        </Button>
      }
    >
      <ScreenMain
        header={
          <ScreenHeader
            title={t("onboarding.signIn.title")}
            sub={t("onboarding.signIn.sub")}
          />
        }
      >
        <div
          className="flex flex-col items-center gap-[14px]"
          aria-live="polite"
        >
          {accountLine}
          {waiting !== null ? (
            <div className="flex flex-wrap items-center justify-center gap-x-3 gap-y-2 text-small">
              <span className="text-ink-3" data-server-sign-in-waiting>
                {t(`${SIGN_IN}.waiting`)}
              </span>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => void act(() => commands.reopenServerSignIn())}
              >
                {t(`${SIGN_IN}.reopen`)}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void act(() => commands.cancelServerSignIn())}
              >
                {t(`${SIGN_IN}.cancel`)}
              </Button>
            </div>
          ) : (
            account === null &&
            providers.length > 0 && (
              <div className="flex flex-col items-center gap-[8px]">
                {providers.map((provider) => (
                  <Button
                    key={provider.id}
                    variant="primary"
                    size="lg"
                    disabled={busy}
                    onClick={() =>
                      void act(() =>
                        commands.startServerSignIn(
                          provider.id,
                          callbackPage(t),
                        ),
                      )
                    }
                  >
                    {providerButtonText(t, provider)}
                  </Button>
                ))}
              </div>
            )
          )}
          {failureLine}
          {unreachable && !said && (
            <p className="m-0 text-small text-warning">
              {t(FAILURE_TEXT.unreachable)}
            </p>
          )}
          {account === null && providers.length > 0 && (
            <p className="m-0 text-small text-ink-3">
              {t("onboarding.signIn.browser")}
            </p>
          )}
        </div>
      </ScreenMain>
    </OnboardingShell>
  );
};
