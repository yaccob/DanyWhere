// DanyWhere: the button "Restart Now" in the notice "New version
// installed" (`PackageReplaced`): Homebrew, apt or dnf put another version
// in DanyWhere's place, which it starts as by itself once nothing runs.
// The button asks for it now: the window, in which the person pressed it,
// holds the restart up no more, and the new version opens it again; what
// else runs that a restart would cut off is waited for and named here, and
// text typed in the window or something begun there and not saved, which
// the restart loses, is named beside the button before (`updates::replaced::RestartNow`).
import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type RestartNow, type WaitsFor } from "@/bindings";

const WAITS_FOR_KEYS: Record<WaitsFor, string> = {
  dictation: "errors.restartNow.waitsFor.dictation",
  work: "errors.restartNow.waitsFor.work",
  context_keys: "errors.restartNow.waitsFor.contextKeys",
  typed_keys: "errors.restartNow.waitsFor.typedKeys",
  clipboard: "errors.restartNow.waitsFor.clipboard",
  download: "errors.restartNow.waitsFor.download",
  copy: "errors.restartNow.waitsFor.copy",
  notice: "errors.restartNow.waitsFor.notice",
  update: "errors.restartNow.waitsFor.update",
  history_clear: "errors.restartNow.waitsFor.historyClear",
};

/** What the backend says the button offers, as it changes. */
function useRestartNow(): RestartNow {
  const [state, setState] = useState<RestartNow>({ state: "not_offered" });
  useEffect(() => {
    let live = true;
    // Asked once the listener is in place: a change between the two is
    // never lost, and the answer, older, never overwrites a change heard
    // meanwhile.
    let heard = false;
    const unlisten = events.restartNowChanged.listen((event) => {
      heard = true;
      if (live) setState(event.payload);
    });
    void unlisten
      .then(() => commands.getRestartNow())
      .then((now) => {
        // No answer to read (a command that broke off) offers nothing.
        if (live && !heard && now) setState(now);
      });
    return () => {
      live = false;
      void unlisten.then((stop) => stop());
    };
  }, []);
  return state;
}

export const RestartNowButton: React.FC<{ titleId: string }> = ({
  titleId,
}) => {
  const { t, i18n } = useTranslation();
  const state = useRestartNow();
  const [pressed, setPressed] = useState(false);
  const lostId = useId();

  if (state.state === "not_offered") return null;

  const unsaved =
    (state.state === "offered" || state.state === "waiting") &&
    state.unsaved_text;
  const lost = unsaved ? (
    <p id={lostId} className="mt-1 text-warning">
      {t("errors.restartNow.unsavedText")}
    </p>
  ) : null;

  if (state.state === "offered") {
    return (
      <>
        <button
          type="button"
          // A second press asks nothing more; the backend restarts once
          // whatever it hears.
          aria-disabled={pressed}
          aria-describedby={unsaved ? `${titleId} ${lostId}` : titleId}
          onClick={() => {
            if (pressed) return;
            setPressed(true);
            void commands.restartNow();
          }}
          className="mt-1 block cursor-pointer rounded-sm text-text underline underline-offset-2 focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary aria-disabled:cursor-default aria-disabled:opacity-60"
        >
          {t("errors.restartNow.button")}
        </button>
        {lost}
      </>
    );
  }

  const line =
    state.state === "restarting" || state.waits_for.length === 0
      ? t("errors.restartNow.restarting")
      : t("errors.restartNow.waiting", {
          what: new Intl.ListFormat(i18n.language, {
            style: "long",
            type: "conjunction",
          }).format(state.waits_for.map((kind) => t(WAITS_FOR_KEYS[kind]))),
        });
  return (
    <>
      {/* A live region: what it waits for changes while it waits. */}
      <p role="status" className="mt-1 text-text">
        {line}
      </p>
      {lost}
    </>
  );
};
