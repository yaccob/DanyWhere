// DanyWhere: the line above History's list that says how long entries stay
// ("Entries stay for 90 days. Change") and the question behind "Change".
// Choosing a shorter time first says how many entries go now, from the
// backend's count (★ entries stay); Cancel leaves everything as it was.
import React, { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ClearCount, type HistoryKeepFor } from "@/bindings";
import { useSettings } from "../../../hooks/useSettings";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { goingOf, isShorter, KEEP_OPTIONS, keepKey } from "./historyClear";
import { undosOver } from "./undoClearing";

export const HistoryKeepLine: React.FC = () => {
  const { t } = useTranslation();
  const { settings, refreshSettings } = useSettings();
  const current: HistoryKeepFor = settings?.history_keep_for ?? "forever";
  const [open, setOpen] = useState(false);
  const [choice, setChoice] = useState<HistoryKeepFor>(current);
  const [asking, setAsking] = useState<ClearCount | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const cancelRef = useRef<HTMLButtonElement>(null);

  const openQuestion = () => {
    setChoice(current);
    setAsking(null);
    setFailed(false);
    setBusy(false);
    setOpen(true);
  };

  const store = async () => {
    setBusy(true);
    try {
      const result = await commands.changeHistoryKeepForSetting(choice);
      if (result.status !== "ok") {
        setFailed(true);
        setBusy(false);
        return;
      }
      await refreshSettings();
      setOpen(false);
    } catch {
      setFailed(true);
      setBusy(false);
    }
  };

  const apply = async () => {
    if (!isShorter(choice, current)) {
      await store();
      return;
    }
    setBusy(true);
    try {
      await undosOver();
      const result = await commands.countHistoryBeyond(choice);
      if (result.status !== "ok") {
        setFailed(true);
        setBusy(false);
        return;
      }
      setBusy(false);
      if (goingOf(result.data, false) === 0) {
        await store();
      } else {
        setAsking(result.data);
      }
    } catch {
      setFailed(true);
      setBusy(false);
    }
  };

  const going = asking ? goingOf(asking, false) : 0;
  const label = (keep: HistoryKeepFor) =>
    t(`settings.history.keep.${keepKey(keep)}`);

  return (
    <>
      <p className="px-4 text-xs text-ink-2">
        {t(`settings.history.keep.line.${keepKey(current)}`)}{" "}
        <button
          type="button"
          onClick={openQuestion}
          className="cursor-pointer text-logo-primary underline underline-offset-2"
        >
          {t("settings.history.keep.change")}
        </button>
      </p>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title={t("settings.history.keep.title")}
        closeLabel={t("settings.history.clear.close")}
        initialFocusRef={cancelRef}
        footer={
          <>
            <Button
              ref={cancelRef}
              variant="secondary"
              size="sm"
              onClick={() => setOpen(false)}
            >
              {t("settings.history.clear.cancel")}
            </Button>
            {asking ? (
              <Button
                variant="danger"
                size="sm"
                disabled={busy}
                onClick={store}
              >
                {t("settings.history.keep.confirm", {
                  entries: t("settings.history.entriesCount", {
                    count: going,
                  }),
                })}
              </Button>
            ) : (
              <Button
                variant="primary"
                size="sm"
                disabled={busy || choice === current}
                onClick={apply}
              >
                {t("settings.history.keep.apply")}
              </Button>
            )}
          </>
        }
      >
        <div className="space-y-3 text-sm text-text">
          {asking ? (
            <p role="status">
              {t("settings.history.keep.deletes", {
                entries: t("settings.history.entriesCount", { count: going }),
              })}{" "}
              {asking.saved > 0 && t("settings.history.keep.starsStay")}
            </p>
          ) : (
            <fieldset className="space-y-2">
              <legend className="mb-1 text-xs font-medium uppercase tracking-wide text-ink-3">
                {t("settings.history.keep.legend")}
              </legend>
              {KEEP_OPTIONS.map((option) => (
                <label key={option} className="flex items-center gap-2">
                  <input
                    type="radio"
                    name="history-keep-for"
                    checked={choice === option}
                    onChange={() => setChoice(option)}
                  />
                  <span>{label(option)}</span>
                </label>
              ))}
            </fieldset>
          )}
          {failed && (
            <p role="status" className="text-ink-2">
              {t("settings.history.keep.failed")}
            </p>
          )}
        </div>
      </Dialog>
    </>
  );
};
