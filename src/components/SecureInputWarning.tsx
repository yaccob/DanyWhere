import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { BookOpen, TriangleAlert, X } from "lucide-react";
import { commands, type KeyLock, type SecureInputStatus } from "@/bindings";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { useOsType } from "@/hooks/useOsType";
import { combinationNamer, keyLockStep } from "@/lib/keyLock";
import { MANUAL_PAGES } from "@/lib/manual";

/**
 * Compact warning banner shown while macOS Secure Input is stuck on.
 *
 * Secure Input (password fields, Terminal's "Secure Keyboard Entry", a stuck
 * loginwindow) blocks key events from reaching Handy's keyboard listener, so
 * keyed shortcuts silently stop firing (issue #1578). The backend monitor
 * emits `secure-input-changed` on state transitions; `sustained` filters out
 * the normal momentary activation from focusing a password field.
 * DanyWhere: the remedies are a chapter of its own manual
 * (`MANUAL_PAGES.secureInput`), which "How to fix" shows; under the message
 * stand the affected shortcuts and the step that most likely helps
 * (`danywhere_core::key_lock`).
 */
const SecureInputWarning: React.FC = () => {
  const { t, i18n } = useTranslation();
  const osType = useOsType();
  const [status, setStatus] = useState<SecureInputStatus | null>(null);
  const [lock, setLock] = useState<KeyLock | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const showManualPage = useShowManualPage();

  const refresh = useCallback(async () => {
    try {
      setStatus(await commands.getSecureInputStatus());
    } catch (e) {
      console.warn("Failed to fetch secure input status:", e);
    }
  }, []);

  useEffect(() => {
    refresh();
    const unlisten = listen<SecureInputStatus>(
      "secure-input-changed",
      (event) => setStatus(event.payload),
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [refresh]);

  // Only warn when the user is actually impacted: a binding is degraded
  // (side-specific matching widened) or dead (e.g. fn+key), or they ran into
  // the blocked shortcut recorder. When the fallback covers everything
  // transparently — and nothing else surfaced — stay silent; the backend
  // still logs.
  const impacted =
    status !== null &&
    ((status.sustained &&
      (status.degraded_bindings.length > 0 ||
        status.uncovered_bindings.length > 0)) ||
      status.recorder_blocked);

  // A dismissal lasts for the current episode only: once the condition
  // clears, the next occurrence warns again. The tray badge is the
  // persistent indicator and is not dismissible.
  useEffect(() => {
    if (!impacted) {
      setDismissed(false);
    }
  }, [impacted]);

  // Every status can come with other shortcuts or another app.
  useEffect(() => {
    if (!impacted) return;
    let current = true;
    commands
      .getKeyLock()
      .then((next) => current && setLock(next))
      .catch((e) => console.warn("Failed to fetch the affected keys:", e));
    return () => {
      current = false;
    };
  }, [impacted, status]);

  if (!impacted || dismissed) {
    return null;
  }

  const nameOf = combinationNamer(osType, t, i18n.language);
  const affected = lock && [
    ...lock.holds.map((keys) => t("secureInput.hold", { keys: nameOf(keys) })),
    ...[...lock.ends, ...lock.others].map(nameOf),
  ];
  const details = lock && [
    ...(affected && affected.length > 0
      ? [t("secureInput.affected", { keys: affected.join(", ") })]
      : []),
    lock.remedy === "text_field"
      ? t("secureInput.clickTextField", { name: lock.holder ?? "" })
      : keyLockStep(lock, t),
  ];

  const affectedCount = new Set([
    ...status.uncovered_bindings,
    ...status.degraded_bindings,
  ]).size;
  const countSuffix = affectedCount === 1 ? "one" : "other";
  const message =
    affectedCount > 0
      ? status.culprit_name !== null
        ? t(`secureInput.blockedWithCulprit_${countSuffix}`, {
            name: status.culprit_name,
            count: affectedCount,
          })
        : t(`secureInput.blockedNoCulprit_${countSuffix}`, {
            count: affectedCount,
          })
      : status.culprit_name !== null
        ? t("secureInput.recorderBlockedWithCulprit", {
            name: status.culprit_name,
          })
        : t("secureInput.recorderBlockedNoCulprit");

  return (
    <div className="w-full rounded-lg border border-transparent bg-warning-wash px-3 py-2.5">
      <div className="flex items-center gap-3">
        <TriangleAlert className="h-5 w-5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1 text-sm leading-5">
          <p className="font-medium">{message}</p>
          {details?.map((line) => (
            <p key={line} data-key-lock className="text-ink-2">
              {line}
            </p>
          ))}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <button
            onClick={() => showManualPage(MANUAL_PAGES.secureInput)}
            className="cursor-pointer whitespace-nowrap rounded px-2 py-1.5 text-sm font-medium text-text hover:text-warning focus:outline-none focus:ring-1 focus:ring-warning"
          >
            <span className="flex items-center gap-1 border-b border-current leading-4">
              {t("secureInput.learnMore")}
              <BookOpen className="h-3.5 w-3.5" aria-hidden="true" />
            </span>
          </button>
          <button
            onClick={() => setDismissed(true)}
            aria-label={t("secureInput.dismiss")}
            className="cursor-pointer rounded p-1.5 text-ink-3 hover:bg-warning-wash hover:text-warning focus:outline-none focus:ring-1 focus:ring-warning"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>
    </div>
  );
};

export default SecureInputWarning;
