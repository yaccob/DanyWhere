/**
 * DanyWhere: a page that shows what the server offers looks at it while
 * it is open: it asks `get_server_state` at once and then every
 * `SERVER_LOOK_MS`, and the backend decides whether that asks the server
 * (`SharplightClient::look`: when a look begins or the window gets the
 * focus again, and while it stays open only while the server isn't
 * reached). The page Server and the page Models look alike; what changes
 * comes to the page Models as `DictationPlaceChanged`.
 */
import { useEffect } from "react";
import { commands } from "@/bindings";

/** How often an open page looks again. */
export const SERVER_LOOK_MS = 2000;

/** Looks at the server while the component shows. */
export const useLookAtServer = (everyMs: number = SERVER_LOOK_MS) => {
  useEffect(() => {
    let current = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      Promise.resolve()
        .then(() => commands.getServerState())
        // Nothing to do with the answer: a change comes as an event.
        .catch(() => {})
        .finally(() => {
          if (current) again = setTimeout(look, everyMs);
        });
    };
    look();
    return () => {
      current = false;
      clearTimeout(again);
    };
  }, [everyMs]);
};
