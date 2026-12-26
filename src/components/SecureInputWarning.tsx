import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { BookOpen, TriangleAlert, X } from "lucide-react";
import { commands, events, type KeyLockBar } from "@/bindings";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { useOsType } from "@/hooks/useOsType";
import { combinationNamer, keyLockStep } from "@/lib/keyLock";
import { MANUAL_PAGES } from "@/lib/manual";

/**
 * Compact warning banner shown while macOS Secure Input is stuck on.
 *
 * Secure Input (password fields, Terminal's "Secure Keyboard Entry", a stuck
 * loginwindow) blocks key events from reaching Handy's keyboard listener, so
 * keyed shortcuts silently stop firing (issue #1578).
 * DanyWhere: whether there is anything to say, which shortcuts, and whether
 * the person closed the bar decides the backend for both windows
 * (`danywhere_core::key_lock::bar`), asked again at each
 * `secure-input-changed`; the bar counts what it names. The remedies are a
 * chapter of its own manual (`MANUAL_PAGES.secureInput`), which "How to fix"
 * shows.
 */
const SecureInputWarning: React.FC = () => {
  const { t, i18n } = useTranslation();
  const osType = useOsType();
  const [bar, setBar] = useState<KeyLockBar | null>(null);
  const asked = useRef(0);
  const showManualPage = useShowManualPage();

  const refresh = useCallback(async () => {
    const ask = ++asked.current;
    try {
      const next = await commands.getKeyLockBar();
      if (ask === asked.current) setBar(next);
    } catch (e) {
      console.warn("Failed to fetch the affected keys:", e);
    }
  }, []);

  useEffect(() => {
    refresh();
    const unlisten = events.secureInputChanged.listen(() => refresh());
    return () => {
      asked.current++;
      unlisten.then((fn) => fn());
    };
  }, [refresh]);

  const close = async () => {
    asked.current++;
    setBar(null);
    try {
      await commands.closeKeyLockBar();
    } catch (e) {
      console.warn("Failed to close the bar:", e);
    }
  };

  if (!bar) {
    return null;
  }

  const { culprit, lock } = bar;
  const nameOf = combinationNamer(osType, t, i18n.language);
  const affected = [
    ...lock.holds.map((keys) => t("secureInput.hold", { keys: nameOf(keys) })),
    ...[...lock.ends, ...lock.instructions, ...lock.others].map(nameOf),
  ];
  const details = [
    ...(affected.length > 0
      ? [t("secureInput.affected", { keys: affected.join(", ") })]
      : []),
    lock.remedy === "text_field"
      ? t("secureInput.clickTextField", { name: lock.holder ?? "" })
      : keyLockStep(lock, t),
  ];

  const count = affected.length;
  const countSuffix = count === 1 ? "one" : "other";
  const message =
    count > 0
      ? culprit !== null
        ? t(`secureInput.blockedWithCulprit_${countSuffix}`, {
            name: culprit,
            count,
          })
        : t(`secureInput.blockedNoCulprit_${countSuffix}`, { count })
      : culprit !== null
        ? t("secureInput.recorderBlockedWithCulprit", { name: culprit })
        : t("secureInput.recorderBlockedNoCulprit");

  return (
    <div className="w-full rounded-lg border border-transparent bg-warning-wash px-3 py-2.5">
      <div className="flex items-center gap-3">
        <TriangleAlert className="h-5 w-5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1 text-sm leading-5">
          <p className="font-medium">{message}</p>
          {details.map((line) => (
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
            onClick={close}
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
