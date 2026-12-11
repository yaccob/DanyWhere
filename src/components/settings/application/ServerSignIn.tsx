import React, { useCallback, useEffect, useId, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Eye, EyeOff } from "lucide-react";
import {
  commands,
  events,
  type CallbackPage,
  type ServerSignInFailure,
  type ServerSignInState,
} from "@/bindings";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";

// The page's texts keep the key they had as a row of the Debug page.
const TEXTS = "settings.advanced.danywhereServer";
const SIGN_IN = `${TEXTS}.sharplight.signIn`;

/** Each failure's sentence, by the backend's code. */
const FAILURE_TEXT: Record<ServerSignInFailure, string> = {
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

/** The two sentences the browser shows after the callback, in the app's
 * language. */
const callbackPage = (t: TFunction): CallbackPage => ({
  success: t(`${SIGN_IN}.callback.success`),
  failure: t(`${SIGN_IN}.callback.failure`),
});

/**
 * DanyWhere: how DanyWhere gets into a Sharplight server, on the page Server
 * (sidecar qa/2026-12-11_0131_auftrag-stufe-2-anmeldung-aus-der-app-bauen.md):
 * a sign-in through the browser with one of the providers the server offers
 * (`get_server_sign_in`), or, without one, a key pasted from the server's
 * console. Rows of the page's grid of fields, under the address: the
 * sign-in, then the key.
 *
 * The key is no setting: it lies in the sign-ins' file and is written with
 * `set_sharplight_access_key`, so it never comes back to the window; the
 * field is empty and says whether one is stored. The block asks the backend
 * again whenever the page does (`asked`), and after a sign-in ended
 * (`server-sign-in-finished`); whatever changes what the link sends makes
 * the page ask at once (`onChanged`).
 */
export const SharplightAccess: React.FC<{
  /** Counts the page's questions; the block asks again with each. */
  asked: number;
  /** The link's key or sign-in changed: the page asks again at once. */
  onChanged: () => void;
}> = ({ asked, onChanged }) => {
  const { t } = useTranslation();
  const keyId = useId();
  const [state, setState] = useState<ServerSignInState | null>(null);
  const [loaded, setLoaded] = useState(0);
  const reload = useCallback(() => setLoaded((count) => count + 1), []);
  /** Why the last sign-in or action failed, until the next one. */
  const [failure, setFailure] = useState<ServerSignInFailure | null>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState("");
  const [shown, setShown] = useState(false);

  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getServerSignIn())
      .then((now) => {
        if (current) setState(now ?? null);
      })
      .catch(() => {
        // Without an answer the page shows the key field alone.
        if (current) setState(null);
      });
    return () => {
      current = false;
    };
  }, [asked, loaded]);

  useEffect(() => {
    const listening = events.serverSignInFinished.listen((event) => {
      setFailure(event.payload.error ?? null);
      reload();
      onChanged();
    });
    return () => {
      void listening.then((stop) => stop());
    };
  }, [reload, onChanged]);

  /** Runs `action`, then asks the backend again; an action that fails
   * says so in the block's sentence. */
  const act = async (
    action: () => Promise<{ status: "ok" | "error" } | void>,
    { changes = false }: { changes?: boolean } = {},
  ) => {
    setBusy(true);
    setFailure(null);
    let ok = true;
    try {
      const result = await action();
      ok = !result || result.status === "ok";
    } catch {
      ok = false;
    }
    setBusy(false);
    if (!ok) setFailure("failed");
    reload();
    if (changes && ok) onChanged();
  };

  const providers = state?.providers ?? [];
  const account = state?.account ?? null;
  const waiting = state?.in_progress ?? null;
  const keyStored = state?.key_stored ?? false;
  // What just happened says more than the standing state; both alike once.
  const said = failure ?? state?.problem ?? null;
  const console = said === "not_unlocked" ? (state?.console ?? null) : null;
  const offered = providers.length > 0;
  const nameOf = (id: string) =>
    providers.find((provider) => provider.id === id)?.name ??
    KNOWN_NAMES[id] ??
    id;

  const commitKey = async () => {
    const next = draft.trim();
    if (next === "") {
      // Leaving the field empty removes nothing: "Remove" does.
      setDraft("");
      return;
    }
    await act(
      async () => {
        const result = await commands.setSharplightAccessKey(next);
        if (result.status === "ok") setDraft("");
        return result;
      },
      { changes: true },
    );
  };

  const ShownIcon = shown ? EyeOff : Eye;
  const block = offered || account !== null || waiting !== null || said;
  return (
    <>
      {block && (
        <div
          data-server-sign-in
          className="col-span-3 py-1 space-y-2 text-sm"
          aria-live="polite"
        >
          {account && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <span className="min-w-0" data-server-account>
                {account.email
                  ? t(`${SIGN_IN}.signedIn`, {
                      email: account.email,
                      provider: nameOf(account.provider),
                    })
                  : t(`${SIGN_IN}.signedInNoEmail`, {
                      provider: nameOf(account.provider),
                    })}
              </span>
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                onClick={() =>
                  void act(() => commands.signOutOfServer(), {
                    changes: true,
                  })
                }
              >
                {t(`${SIGN_IN}.signOut`)}
              </Button>
            </div>
          )}
          {said && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <span
                className={`min-w-0 ${said === "cancelled" ? "text-ink-3" : "text-warning"}`}
                data-server-sign-in-failure={said}
              >
                {t(FAILURE_TEXT[said])}
              </span>
              {console && (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void openUrl(console)}
                >
                  {t(`${SIGN_IN}.openConsole`)}
                </Button>
              )}
            </div>
          )}
          {waiting !== null ? (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <span className="min-w-0 text-ink-3" data-server-sign-in-waiting>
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
            offered && (
              <div className="flex flex-wrap gap-2" data-server-providers>
                {providers.map((provider) => (
                  <Button
                    key={provider.id}
                    variant="secondary"
                    size="sm"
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
                    {OWN_BUTTON[provider.id]
                      ? t(OWN_BUTTON[provider.id])
                      : t(`${SIGN_IN}.with.other`, { name: provider.name })}
                  </Button>
                ))}
              </div>
            )
          )}
        </div>
      )}
      {offered && (
        <p className="col-span-3 text-xs text-ink-3">{t(`${SIGN_IN}.orKey`)}</p>
      )}
      <label htmlFor={keyId} className="text-xs text-ink-3">
        {t(`${TEXTS}.accessKey`)}
      </label>
      <Input
        id={keyId}
        type={shown ? "text" : "password"}
        variant="compact"
        className="w-full min-w-0"
        dir="ltr"
        value={draft}
        placeholder={keyStored ? t(`${SIGN_IN}.keyStored`) : undefined}
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        autoComplete="off"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => void commitKey()}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        disabled={busy}
      />
      <button
        type="button"
        className="rounded p-1 text-ink-3 hover:text-ink-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
        aria-label={t(
          shown ? `${TEXTS}.hideAccessKey` : `${TEXTS}.showAccessKey`,
        )}
        onClick={() => setShown((now) => !now)}
      >
        <ShownIcon className="size-4" aria-hidden="true" />
      </button>
      {keyStored && (
        <>
          <span aria-hidden="true" />
          <div>
            <Button
              variant="danger-ghost"
              size="sm"
              disabled={busy}
              onClick={() =>
                void act(() => commands.setSharplightAccessKey(""), {
                  changes: true,
                })
              }
            >
              {t(`${SIGN_IN}.removeKey`)}
            </Button>
          </div>
          <span aria-hidden="true" />
        </>
      )}
    </>
  );
};
