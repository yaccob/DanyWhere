import { useCallback, useEffect, useState } from "react";
import {
  commands,
  events,
  type ServerSignInFailure,
  type ServerSignInState,
  type ServerState,
} from "@/bindings";

/** How often the server's way asks again, out of the box. */
export const SERVER_RECHECK_MS = 3000;

export interface ServerAccess {
  /** The sign-in as the page Server shows it; null until it answered. */
  signIn: ServerSignInState | null;
  /** The link to the server of the kind chosen; null until it answered. */
  state: ServerState | null;
  /** Why the last sign-in failed, from its event, until the next action. */
  failure: ServerSignInFailure | null;
  setFailure: (failure: ServerSignInFailure | null) => void;
  /** Ask again at once. */
  reload: () => void;
}

/**
 * DanyWhere: the sign-in to DanyWhere's server and the link to it, as the
 * onboarding's server way shows them (sidecar qa 2026-12-11_1340). Asked
 * while `enabled`, again every `everyMs`, and at once after a sign-in
 * ended. Asking here reads what the backend's link knows; it has the link
 * ask the server only as a look (`get_server_state`, the link's `look`):
 * once when the screen opens or its window gets the focus again (at most
 * every `ASK_GAP`), and while the screen stays in front only while the
 * server isn't reached, in the retry rhythm. A person not let in yet is
 * asked about at least once a minute while the screen is in front
 * (`UNLOCK_LOOK_EVERY`, as the sign-in's own `REFUSED_PAUSE`), and in the
 * retry rhythm, up to every five minutes, while nobody looks; so "Almost
 * there" turns into "You're in" without a click, and these asks only read
 * the answer.
 */
export const useServerAccess = (
  enabled: boolean,
  everyMs: number = SERVER_RECHECK_MS,
): ServerAccess => {
  const [signIn, setSignIn] = useState<ServerSignInState | null>(null);
  const [state, setState] = useState<ServerState | null>(null);
  const [failure, setFailure] = useState<ServerSignInFailure | null>(null);
  const [asked, setAsked] = useState(0);
  const reload = useCallback(() => setAsked((count) => count + 1), []);

  useEffect(() => {
    if (!enabled) return;
    let current = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    Promise.resolve()
      .then(() =>
        Promise.all([commands.getServerSignIn(), commands.getServerState()]),
      )
      .then(([nowSignIn, nowState]) => {
        if (!current) return;
        setSignIn(nowSignIn ?? null);
        setState(nowState ?? null);
      })
      .catch(() => {
        // Without an answer the screens show what they knew.
      })
      .finally(() => {
        if (current) again = setTimeout(reload, everyMs);
      });
    return () => {
      current = false;
      clearTimeout(again);
    };
  }, [enabled, asked, everyMs, reload]);

  useEffect(() => {
    if (!enabled) return;
    const listening = events.serverSignInFinished.listen((event) => {
      setFailure(event.payload.error ?? null);
      reload();
    });
    return () => {
      void listening.then((stop) => stop());
    };
  }, [enabled, reload]);

  return { signIn, state, failure, setFailure, reload };
};
