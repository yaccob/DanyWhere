import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import { undosOver } from "./history/undoClearing";
import {
  commands,
  type RecordingStorageLimit,
  type RecordingStorageUsage,
  type RecordingsOverLimit,
} from "@/bindings";
import {
  STORAGE_LIMITS,
  formatStorageSize,
  protectedExceedsLimit,
  storageLimitBytes,
} from "@/lib/utils/storageSize";
import { formatDate } from "@/utils/dateFormat";

interface RecordingStorageLimitProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** What the limit `limit` would delete now, by the backend's count; `null`
 * where that can't be told. An "Undo" under way is over first: what it
 * brings back counts too. */
const countOver = async (
  limit: RecordingStorageLimit,
): Promise<RecordingsOverLimit | null> => {
  try {
    await undosOver();
    const result = await commands.countRecordingsOverLimit(limit);
    return result.status === "ok" ? result.data : null;
  } catch (error) {
    console.error("Failed to count the recordings over a limit:", error);
    return null;
  }
};

/** How much space History's recordings may take; replaces the count and age options.
 * DanyWhere: a limit that deletes recordings now asks first, with their number
 * and the oldest one's date, and the yes counts once more: where something
 * else would go by then, such as after another dictation, the question stays
 * with the new numbers. A larger limit is counted too: more than the one in use
 * can be there, such as after an "Undo". */
export const RecordingStorageLimitSetting: React.FC<RecordingStorageLimitProps> =
  React.memo(({ descriptionMode = "tooltip", grouped = false }) => {
    const { t, i18n } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const limit: RecordingStorageLimit =
      getSetting("recording_storage_limit") ?? "mb_500";
    const [usage, setUsage] = useState<RecordingStorageUsage | null>(null);

    const [asking, setAsking] = useState<{
      limit: RecordingStorageLimit;
      over: RecordingsOverLimit;
    } | null>(null);
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState(false);
    const cancelRef = useRef<HTMLButtonElement>(null);
    /** Counts the choices and answers: a count that ends after a newer one
     * decides nothing. */
    const latest = useRef(0);

    const store = (value: RecordingStorageLimit) =>
      updateSetting("recording_storage_limit", value);

    const choose = async (value: RecordingStorageLimit) => {
      const turn = ++latest.current;
      setFailed(false);
      if (storageLimitBytes(value) === null) {
        await store(value);
        return;
      }
      const over = await countOver(value);
      if (turn !== latest.current) return;
      if (over === null) setFailed(true);
      else if (over.recordings === 0) await store(value);
      else setAsking({ limit: value, over });
    };

    const close = () => {
      latest.current += 1;
      setAsking(null);
      setBusy(false);
      setFailed(false);
    };

    const confirm = async () => {
      if (!asking) return;
      const turn = ++latest.current;
      setBusy(true);
      setFailed(false);
      const over = await countOver(asking.limit);
      if (turn !== latest.current) return;
      setBusy(false);
      if (over === null) {
        setFailed(true);
        return;
      }
      const asSaid =
        over.recordings === asking.over.recordings &&
        over.oldest === asking.over.oldest;
      if (over.recordings > 0 && !asSaid) {
        setAsking({ limit: asking.limit, over });
        return;
      }
      close();
      await store(asking.limit);
    };

    const going = asking
      ? t("settings.debug.recordingStorage.recordingsCount", {
          count: asking.over.recordings,
        })
      : "";
    const failure = failed && (
      <p role="status" className="text-xs text-ink-2">
        {t("settings.history.keep.failed")}
      </p>
    );

    // Read again once a change is stored: the new limit may have removed
    // recordings.
    const storing = isUpdating("recording_storage_limit");
    useEffect(() => {
      let cancelled = false;
      commands
        .getRecordingStorageUsage()
        .then((result) => {
          if (!cancelled && result.status === "ok") setUsage(result.data);
        })
        .catch((error) =>
          console.error("Failed to read recording storage usage:", error),
        );
      return () => {
        cancelled = true;
      };
    }, [limit, storing]);

    const options = STORAGE_LIMITS.map((value) => {
      const bytes = storageLimitBytes(value);
      return {
        value,
        label:
          bytes === null
            ? t("settings.debug.recordingStorage.unlimited")
            : formatStorageSize(bytes, i18n.language),
      };
    });

    return (
      <SettingContainer
        title={t("settings.debug.recordingStorage.title")}
        description={t("settings.debug.recordingStorage.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      >
        <div className="flex flex-col items-end gap-1">
          <Dropdown
            ariaLabel={t("settings.debug.recordingStorage.title")}
            options={options}
            selectedValue={limit}
            onSelect={(value) => void choose(value as RecordingStorageLimit)}
            disabled={storing}
          />
          {usage && (
            <p className="text-xs text-ink-3 text-right max-w-xs">
              {protectedExceedsLimit(usage, limit)
                ? t("settings.debug.recordingStorage.protectedOverLimit", {
                    size: formatStorageSize(
                      usage.protected_bytes,
                      i18n.language,
                    ),
                  })
                : t("settings.debug.recordingStorage.usage", {
                    size: formatStorageSize(usage.total_bytes, i18n.language),
                  })}
            </p>
          )}
          {!asking && failure}
        </div>
        <Dialog
          open={asking !== null}
          onOpenChange={(open) => {
            if (!open) close();
          }}
          title={t("settings.debug.recordingStorage.title")}
          closeLabel={t("settings.history.clear.close")}
          initialFocusRef={cancelRef}
          footer={
            <>
              <Button
                ref={cancelRef}
                variant="secondary"
                size="sm"
                onClick={close}
              >
                {t("settings.history.clear.cancel")}
              </Button>
              <Button
                variant="danger"
                size="sm"
                disabled={busy}
                onClick={() => void confirm()}
              >
                {t("settings.history.keep.confirm", { entries: going })}
              </Button>
            </>
          }
        >
          {asking && (
            <div className="space-y-3 text-sm text-text">
              <div role="status" className="space-y-1">
                <p>
                  {t("settings.debug.recordingStorage.deletes", {
                    recordings: going,
                  })}
                </p>
                {asking.over.oldest !== null && (
                  <p>
                    {t("settings.debug.recordingStorage.oldest", {
                      date: formatDate(
                        String(asking.over.oldest),
                        i18n.language,
                      ),
                    })}
                  </p>
                )}
              </div>
              <p>
                {t("settings.debug.recordingStorage.textsStay")}{" "}
                {t("settings.debug.recordingStorage.cantUndo")}
              </p>
              {failure}
            </div>
          )}
        </Dialog>
      </SettingContainer>
    );
  });

RecordingStorageLimitSetting.displayName = "RecordingStorageLimitSetting";
