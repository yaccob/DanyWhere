// DanyWhere: "Clear …" on the page History: one question with three extents
// (all entries, older than …, the ones shown), the boxes "Only the
// recordings" and "Also the entries with ★", and a button that carries the
// number that goes. The number comes from the backend's count, and the
// clearing is held to the newest entry that count saw, so a dictation that
// arrives while the question is open isn't among them. The first focus is on
// Cancel: Enter alone never deletes.
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ClearCount, type ClearRequest } from "@/bindings";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import {
  AGES,
  goingOf,
  requestFor,
  type Age,
  type Extent,
} from "./historyClear";
import { undosOver } from "./undoClearing";

interface ClearHistoryDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Whether a filter or a search is set: only then "the ones shown" is offered. */
  filtered: boolean;
  /** The ids of every entry the filter shows, asked once as the question opens. */
  loadShownIds: () => Promise<number[]>;
}

interface Counted {
  request: ClearRequest;
  count: ClearCount;
}

const nowSeconds = () => Math.floor(Date.now() / 1000);

export const ClearHistoryDialog: React.FC<ClearHistoryDialogProps> = ({
  open,
  onOpenChange,
  filtered,
  loadShownIds,
}) => {
  const { t } = useTranslation();
  const cancelRef = useRef<HTMLButtonElement>(null);
  const [extent, setExtent] = useState<Extent>("older");
  const [age, setAge] = useState<Age>("days90");
  const [shownIds, setShownIds] = useState<number[] | null>(null);
  const [includeSaved, setIncludeSaved] = useState(false);
  const [recordingsOnly, setRecordingsOnly] = useState(false);
  const [counted, setCounted] = useState<Counted | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const asked = useRef(0);

  // The question opens fresh each time, on "the ones shown" where a filter is
  // set. The ids are taken once, here: a filter changed meanwhile doesn't
  // change what this question is about.
  useEffect(() => {
    if (!open) return;
    setExtent(filtered ? "shown" : "older");
    setIncludeSaved(false);
    setRecordingsOnly(false);
    setCounted(null);
    setFailed(false);
    setBusy(false);
    setShownIds(null);
    if (!filtered) return;
    let current = true;
    void loadShownIds().then((ids) => {
      if (current) setShownIds(ids);
    });
    return () => {
      current = false;
    };
    // Only the opening: later changes of the filter are not followed.
  }, [open]);

  useEffect(() => {
    if (!open) return;
    if (extent === "shown" && shownIds === null) {
      setCounted(null);
      return;
    }
    asked.current += 1;
    const ask = asked.current;
    setCounted(null);
    const request = requestFor(
      {
        extent,
        age,
        shownIds: shownIds ?? [],
        includeSaved,
        recordingsOnly,
      },
      nowSeconds(),
      null,
    );
    void undosOver()
      .then(() => commands.countHistoryToClear(request))
      .then((result) => {
        if (ask !== asked.current) return;
        if (result.status === "ok") {
          setFailed(false);
          setCounted({ request, count: result.data });
        } else {
          setFailed(true);
        }
      })
      .catch(() => {
        if (ask === asked.current) setFailed(true);
      });
    // includeSaved only changes the request's flag, not what is counted.
  }, [open, extent, age, shownIds, recordingsOnly]);

  const going = counted ? goingOf(counted.count, includeSaved) : null;

  const confirm = async () => {
    if (!counted || busy) return;
    setBusy(true);
    const request: ClearRequest = {
      ...counted.request,
      include_saved: includeSaved,
      counted_up_to: counted.count.newest,
    };
    try {
      const result = await commands.clearHistory(request);
      if (result.status !== "ok") {
        setFailed(true);
        setBusy(false);
        return;
      }
      if (result.data) {
        useHistoryClearStore
          .getState()
          .show(result.data.batch, result.data.count, recordingsOnly);
      }
      onOpenChange(false);
    } catch {
      setFailed(true);
      setBusy(false);
    }
  };

  const entries = (count: number) =>
    t("settings.history.entriesCount", { count });

  const extents: { value: Extent; label: string }[] = [
    { value: "all", label: t("settings.history.clear.all") },
    { value: "older", label: t("settings.history.clear.older") },
    ...(filtered
      ? [{ value: "shown" as Extent, label: t("settings.history.clear.shown") }]
      : []),
  ];

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("settings.history.clear.title")}
      closeLabel={t("settings.history.clear.close")}
      initialFocusRef={cancelRef}
      footer={
        <>
          <Button
            ref={cancelRef}
            variant="secondary"
            size="sm"
            onClick={() => onOpenChange(false)}
          >
            {t("settings.history.clear.cancel")}
          </Button>
          <Button
            variant="danger"
            size="sm"
            disabled={busy || going === null || going === 0}
            onClick={confirm}
          >
            {going === null
              ? t("settings.history.clear.counting")
              : recordingsOnly
                ? t("settings.history.clear.confirmRecordings", {
                    entries: entries(going),
                  })
                : t("settings.history.clear.confirm", {
                    entries: entries(going),
                  })}
          </Button>
        </>
      }
    >
      <div className="space-y-4 text-sm text-text">
        <fieldset className="space-y-2">
          <legend className="mb-1 text-xs font-medium uppercase tracking-wide text-ink-3">
            {t("settings.history.clear.what")}
          </legend>
          {extents.map((choice) => (
            <div key={choice.value} className="flex items-center gap-2">
              <label className="flex items-center gap-2">
                <input
                  type="radio"
                  name="history-clear-extent"
                  value={choice.value}
                  checked={extent === choice.value}
                  onChange={() => setExtent(choice.value)}
                />
                <span>{choice.label}</span>
              </label>
              {choice.value === "older" && (
                <select
                  aria-label={t("settings.history.clear.age")}
                  value={age}
                  onChange={(event) => {
                    setAge(event.target.value as Age);
                    setExtent("older");
                  }}
                  className="rounded-md border border-line bg-background px-2 py-1"
                >
                  {AGES.map((option) => (
                    <option key={option} value={option}>
                      {t(`settings.history.keep.${option}`)}
                    </option>
                  ))}
                </select>
              )}
            </div>
          ))}
        </fieldset>
        <div className="space-y-2">
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={recordingsOnly}
              onChange={(event) => setRecordingsOnly(event.target.checked)}
            />
            <span>{t("settings.history.clear.onlyRecordings")}</span>
          </label>
          {counted && counted.count.saved > 0 && (
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={includeSaved}
                onChange={(event) => setIncludeSaved(event.target.checked)}
              />
              <span>
                {t("settings.history.clear.alsoSaved", {
                  entries: entries(counted.count.saved),
                })}
              </span>
            </label>
          )}
        </div>
        <p role="status" className="min-h-5 text-ink-2">
          {failed
            ? t("settings.history.clear.failed")
            : going === 0
              ? t("settings.history.clear.nothing")
              : ""}
        </p>
        {extent === "all" && !recordingsOnly && (
          <p className="text-ink-2">{t("settings.history.clear.honest")}</p>
        )}
        {extent === "all" &&
          !recordingsOnly &&
          includeSaved &&
          counted &&
          counted.count.set_aside > 0 && (
            <p className="text-ink-2">
              {t("settings.history.clear.setAside", {
                files: counted.count.set_aside,
              })}
            </p>
          )}
      </div>
    </Dialog>
  );
};
