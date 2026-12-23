import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import type { SignInFailure, SignInIntent, SignInProvider } from "@/bindings";
import type { Translate } from "@/lib/displayNames";
import { Button } from "../../../ui/Button";
import { Spinner } from "../../../ui/Spinner";
import {
  signInActive,
  usePostProcessSetupStore,
  type SignInState,
} from "@/stores/postProcessSetupStore";
import { CardLine } from "./SetupCard";

const KEY = "settings.postProcessing.setup.signIn";

/** The name a failure's text gives the sign-in. */
const PROVIDER_NAME: Record<SignInProvider, string> = {
  chatgpt: "ChatGPT",
  openrouter: "OpenRouter",
};

/** The text of each code the backend ends a failed sign-in with; a new
 * code doesn't compile until it has one. "cancelled" ends the sign-in
 * without a failure (`signInFinished` in the store). */
const FAILURE_TEXTS: Record<Exclude<SignInFailure, "cancelled">, string> = {
  timed_out: "timedOut",
  denied: "denied",
  not_eligible: "notEligible",
  no_free_model: "noFreeModel",
  unreachable: "unreachable",
  refused: "refused",
  failed: "didNotWork",
};

/** The line under "Waiting for the browser …". ChatGPT's also says what to
 * do after signing up; OpenRouter brings a new account back to its
 * authorization page by itself, so its line doesn't. */
const WAITING_HINT: Record<SignInProvider, string> = {
  chatgpt: "settings.postProcessing.setup.chatgpt.waitingHint",
  openrouter: `${KEY}.waitingHint`,
};

const isFailureCode = (error: string): error is keyof typeof FAILURE_TEXTS =>
  Object.prototype.hasOwnProperty.call(FAILURE_TEXTS, error);

/** What a failed sign-in's `error` means to the user: a code from starting
 * or ending the sign-in; anything else falls back to `didNotWork`. */
const failureText = (
  t: Translate,
  provider: SignInProvider,
  error: SignInFailure | null,
) => {
  if (error && isFailureCode(error)) {
    return t(`${KEY}.${FAILURE_TEXTS[error]}`, {
      provider: PROVIDER_NAME[provider],
    });
  }
  return t(`${KEY}.didNotWork`);
};

interface SignInButtonProps {
  provider: SignInProvider;
  /** The way of the setup the sign-in is for (`signInIntentOf`). */
  intent?: SignInIntent | null;
  /** The button's text: OpenAI's "Continue with ChatGPT", or "Connect
   * OpenRouter". */
  label: string;
  /** In onboarding "Later" leads, so the button doesn't look like the
   * next step. */
  prominent: boolean;
  inert?: boolean;
  /** OpenRouter's card: ask first whether there is an account, and walk
   * someone without one through creating it (`NewAccountSteps`). */
  askForAccount?: boolean;
}

const OR_KEY = "settings.postProcessing.setup.openrouter";

/**
 * DanyWhere: the two steps of connecting OpenRouter without an account
 * (sidecar qa 2026-11-29_2005_auftrag-openrouter-registrierung). OpenRouter
 * sends a new user from its authorization page to its sign-up and back.
 * "Continue" opens that page again, for example after it was closed. Coming
 * back to DanyWhere moves on to the second step and puts the focus on
 * "Continue". The texts say what comes without quoting OpenRouter's buttons,
 * which may change.
 */
const NewAccountSteps: React.FC<{ signIn: SignInState }> = ({ signIn }) => {
  const { t } = useTranslation();
  const reopenSignIn = usePostProcessSetupStore((s) => s.reopenSignIn);
  const cancelSignIn = usePostProcessSetupStore((s) => s.cancelSignIn);
  const signInCameBack = usePostProcessSetupStore((s) => s.signInCameBack);
  const box = useRef<HTMLDivElement>(null);
  const allowing = signIn.step === "allow";

  // The browser takes the focus; when DanyWhere's window gets it back, the
  // account is most likely there.
  useEffect(() => {
    let left = false;
    const leave = () => {
      left = true;
    };
    const back = () => {
      if (!left) return;
      left = false;
      signInCameBack();
    };
    const visibility = () =>
      document.visibilityState === "hidden" ? leave() : back();
    window.addEventListener("blur", leave);
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      window.removeEventListener("blur", leave);
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [signInCameBack]);

  // Enter goes on at once.
  useEffect(() => {
    if (!allowing) return;
    box.current
      ?.querySelector<HTMLButtonElement>("button[data-continue]")
      ?.focus();
  }, [allowing]);

  const payment = signIn.intent === "credit" ? "paymentCredit" : "paymentFree";
  return (
    <div ref={box} className="space-y-2" aria-live="polite">
      <p className="m-0 inline-flex items-center gap-2 text-sm font-medium text-text">
        <Spinner className="shrink-0" />
        {t(`${KEY}.waiting`)}
      </p>
      <ol className="m-0 list-decimal space-y-2 ps-5 text-sm">
        <li className={allowing ? "text-ink-3" : "text-text"}>
          <span className="inline-flex items-center gap-1 font-medium">
            {t(`${OR_KEY}.newAccount.createTitle`)}
            {allowing && (
              <>
                <Check className="h-4 w-4 text-moss" aria-hidden="true" />
                <span className="sr-only">
                  {t(`${OR_KEY}.newAccount.stepDone`)}
                </span>
              </>
            )}
          </span>
          {!allowing && (
            <ul className="mt-1 list-disc space-y-1 ps-5 text-ink-3">
              <li className="text-pretty">
                {t(`${OR_KEY}.newAccount.quickest`)}
              </li>
              <li className="text-pretty">
                {t(`${OR_KEY}.newAccount.${payment}`)}
              </li>
              <li className="text-pretty">
                {t(`${OR_KEY}.newAccount.keyNotNeeded`)}
              </li>
            </ul>
          )}
        </li>
        <li className="text-text">
          <span className="font-medium">
            {t(`${OR_KEY}.newAccount.allowTitle`)}
          </span>
          {allowing && (
            <>
              <p className="m-0 mt-1 text-pretty text-ink-3">
                {t(`${OR_KEY}.newAccount.allowBody`)}
              </p>
              {/* OpenRouter asked for a code by email before allowing (Dev
                  check of 2026-11-29). */}
              <p className="m-0 mt-1 text-pretty text-ink-3">
                {t(`${OR_KEY}.emailCode`)}
              </p>
            </>
          )}
        </li>
      </ol>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="primary"
          size="sm"
          data-continue=""
          disabled={signIn.phase !== "waiting"}
          onClick={() => void reopenSignIn()}
        >
          {t(`${OR_KEY}.newAccount.continue`)}
        </Button>
        <Button variant="ghost" size="sm" onClick={() => void cancelSignIn()}>
          {t(`${KEY}.cancel`)}
        </Button>
      </div>
    </div>
  );
};

/**
 * DanyWhere: signing in through the browser (sidecar qa 2026-11-26_1955,
 * section 3): the button, then waiting for the browser's callback with
 * "Open the page again" and "Cancel"; a failed sign-in says why and can
 * start again. OpenRouter's card asks first whether there is an account
 * and shows someone without one the two steps (`NewAccountSteps`).
 */
export const SignInButton: React.FC<SignInButtonProps> = ({
  provider,
  intent = null,
  label,
  prominent,
  inert = false,
  askForAccount = false,
}) => {
  const { t } = useTranslation();
  const signIn = usePostProcessSetupStore((s) => s.signIn);
  const startSignIn = usePostProcessSetupStore((s) => s.startSignIn);
  const reopenSignIn = usePostProcessSetupStore((s) => s.reopenSignIn);
  const cancelSignIn = usePostProcessSetupStore((s) => s.cancelSignIn);
  const mine = signIn?.provider === provider ? signIn : null;
  // Only one sign-in runs at a time; a failed one holds up nothing.
  const otherRunning = signInActive(signIn) && !mine;

  if (mine && mine.phase !== "failed" && mine.newAccount) {
    return <NewAccountSteps signIn={mine} />;
  }

  if (mine && mine.phase !== "failed") {
    return (
      <div className="space-y-2" aria-live="polite">
        <p className="m-0 inline-flex items-center gap-2 text-sm font-medium text-text">
          <Spinner className="shrink-0" />
          {t(`${KEY}.waiting`)}
        </p>
        <CardLine tone="quiet">{t(WAITING_HINT[provider])}</CardLine>
        {provider === "openrouter" && (
          <CardLine tone="quiet">{t(`${OR_KEY}.emailCode`)}</CardLine>
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            variant="secondary"
            size="sm"
            disabled={mine.phase !== "waiting"}
            onClick={() => void reopenSignIn()}
          >
            {t(`${KEY}.reopen`)}
          </Button>
          <Button variant="ghost" size="sm" onClick={() => void cancelSignIn()}>
            {t(`${KEY}.cancel`)}
          </Button>
        </div>
      </div>
    );
  }

  if (askForAccount && !mine) {
    return (
      <div className="space-y-2 pt-1">
        <p className="m-0 text-sm font-medium text-text text-pretty">
          {t(`${OR_KEY}.haveAccount`)}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button
            variant={prominent ? "primary" : "outline"}
            size="md"
            disabled={inert || otherRunning}
            onClick={() => void startSignIn(provider, intent)}
          >
            {t(`${OR_KEY}.yesConnect`)}
          </Button>
          <Button
            variant={prominent ? "primary" : "outline"}
            size="md"
            disabled={inert || otherRunning}
            onClick={() => void startSignIn(provider, intent, true)}
          >
            {t(`${OR_KEY}.noCreate`)}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-2">
      {mine && (
        <CardLine tone="error">{failureText(t, provider, mine.error)}</CardLine>
      )}
      <Button
        variant={prominent ? "primary" : "outline"}
        size="md"
        disabled={inert || otherRunning}
        onClick={() =>
          void startSignIn(provider, intent, mine?.newAccount ?? false)
        }
      >
        {mine ? t(`${KEY}.tryAgain`) : label}
      </Button>
    </div>
  );
};
