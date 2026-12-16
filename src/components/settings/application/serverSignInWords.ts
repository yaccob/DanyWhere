// DanyWhere: the words of the sign-in to a Sharplight server, shared by the
// page Server (`ServerSignIn.tsx`) and the onboarding's sign-in, so both say
// the same (sidecar qa/2026-12-11_1340_onboarding-mit-server-skizze.md).
import type { TFunction } from "i18next";
import type {
  CallbackPage,
  ServerSignInFailure,
  ServerSignInProvider,
} from "@/bindings";
import i18n from "@/i18n";
import { oldTabTexts } from "@/lib/signInBrowserPage";

// The page's texts keep the key they had as a row of the Debug page.
export const SERVER_TEXTS = "settings.advanced.danywhereServer";
export const SIGN_IN = `${SERVER_TEXTS}.sharplight.signIn`;

/** Each failure's sentence, by the backend's code. */
export const FAILURE_TEXT: Record<ServerSignInFailure, string> = {
  cancelled: `${SIGN_IN}.failure.cancelled`,
  timed_out: `${SIGN_IN}.failure.timedOut`,
  denied: `${SIGN_IN}.failure.denied`,
  not_unlocked: `${SIGN_IN}.failure.notUnlocked`,
  expired: `${SIGN_IN}.failure.expired`,
  unreachable: `${SIGN_IN}.failure.unreachable`,
  busy: `${SIGN_IN}.failure.busy`,
  misconfigured: `${SIGN_IN}.failure.misconfigured`,
  failed: `${SIGN_IN}.failure.failed`,
};

/** The providers whose button has a sentence of its own; any other is
 * "Sign in with <its name>". */
const OWN_BUTTON: Record<string, string> = {
  google: `${SIGN_IN}.with.google`,
  github: `${SIGN_IN}.with.github`,
};

/** The names of the providers DanyWhere's server offers, for an account
 * whose provider the server's list doesn't name (any more). */
const KNOWN_NAMES: Record<string, string> = {
  google: "Google",
  github: "GitHub",
};

/** A provider's button: "Sign in with Google". */
export const providerButtonText = (
  t: TFunction,
  provider: ServerSignInProvider,
): string =>
  OWN_BUTTON[provider.id]
    ? t(OWN_BUTTON[provider.id])
    : t(`${SIGN_IN}.with.other`, { name: provider.name });

/** A provider's name by its id, from the server's list or as known. */
export const providerName = (
  providers: ReadonlyArray<ServerSignInProvider>,
  id: string,
): string =>
  providers.find((provider) => provider.id === id)?.name ??
  KNOWN_NAMES[id] ??
  id;

/** The sentences the browser shows after the callback, and on the tab of
 * a try that is over, in the app's language. */
export const callbackPage = (t: TFunction): CallbackPage => ({
  success: t(`${SIGN_IN}.callback.success`),
  failure: t(`${SIGN_IN}.callback.failure`),
  ...oldTabTexts(t, i18n.language),
});
