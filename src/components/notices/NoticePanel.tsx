import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import type { NoticeAsked, NoticeLevel } from "@/bindings";
import { ProblemReportDialog } from "@/components/settings/about/ProblemReport";
import { NoticeBadgeIcon } from "@/components/icons/NoticeBadgeIcon";
import { noticeDisplay, noticeTitle, separateDetail } from "@/lib/notices";
import { noticeActionLabel, runNoticeAction } from "@/lib/noticeActions";
import { RestartNowButton } from "./RestartNowButton";
import { type LocalNotice, listed, useNoticeStore } from "@/stores/noticeStore";

// Longer than a usual toast: a notice can carry a raw error worth reading.
const TOAST_MS = 8000;

interface NoticeRowProps {
  level: NoticeLevel;
  title: string;
  explanation?: string;
  detail?: string | null;
  action?: LocalNotice["action"];
  /** DanyWhere: offers "Report a Problem…" for a fault of the app. */
  onReport?: () => void;
  /** DanyWhere: "Restart Now", in the notice that a new version waits. */
  restartNow?: boolean;
  onDismiss: () => void;
}

const NoticeRow: React.FC<NoticeRowProps> = ({
  level,
  title,
  explanation,
  detail,
  action,
  onReport,
  restartNow,
  onDismiss,
}) => {
  const { t } = useTranslation();
  const titleId = useId();
  const color = level === "error" ? "text-error" : "text-warning";

  return (
    <div data-notice-row className="flex items-start gap-2.5 px-3 py-2.5">
      <NoticeBadgeIcon className={`mt-[3px] h-3.5 w-3.5 shrink-0 ${color}`} />
      <div className="min-w-0 flex-1 select-text break-words">
        <p id={titleId} className="text-sm font-medium text-text">
          {title}
        </p>
        {explanation && <p className="mt-0.5">{explanation}</p>}
        {detail && <p className="mt-0.5 text-ink-3">{detail}</p>}
        {action && (
          <button
            type="button"
            onClick={action.onClick}
            className="mt-1 cursor-pointer rounded-sm text-text underline underline-offset-2 focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
          >
            {action.label}
          </button>
        )}
        {restartNow && <RestartNowButton titleId={titleId} />}
        {/* DanyWhere: a fault the person can do nothing about offers the
            report, as a second step beside the notice's own. */}
        {onReport && (
          <button
            type="button"
            onClick={onReport}
            aria-describedby={titleId}
            className="mt-1 block cursor-pointer rounded-sm text-ink-2 underline underline-offset-2 hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
          >
            {t("settings.about.problemReport.button")}
          </button>
        )}
      </div>
      <button
        type="button"
        aria-label={t("common.close")}
        onClick={onDismiss}
        className="-me-1 -mt-0.5 shrink-0 cursor-pointer rounded-md p-1 text-ink-3 transition-colors hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
      >
        <X className="h-3.5 w-3.5" />
      </button>
    </div>
  );
};

const NoticeCard: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const toasts = useNoticeStore((s) => s.toasts);
  const panelOpen = useNoticeStore((s) => s.panelOpen);
  const footerShown = useNoticeStore((s) => s.footerShown);
  const hide = useNoticeStore((s) => s.hide);
  const [hovered, setHovered] = useState(false);

  // `toasts` changes with every new notice, which restarts the time.
  useEffect(() => {
    if (panelOpen || hovered) return;
    const timer = setTimeout(hide, TOAST_MS);
    return () => clearTimeout(timer);
  }, [panelOpen, hovered, toasts, hide]);

  // Only the open list closes this way. A toast ends by itself, and dialogs
  // and shortcut capture have their own use for Escape.
  useEffect(() => {
    if (!panelOpen) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // What the page itself closes with it stays open until the next one.
      event.preventDefault();
      hide();
    };
    const handleClickOutside = (event: MouseEvent) => {
      if (!(event.target as Element).closest("[data-notices]")) hide();
    };
    document.addEventListener("keydown", handleKeyDown);
    document.addEventListener("mousedown", handleClickOutside);
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
      document.removeEventListener("mousedown", handleClickOutside);
    };
  }, [panelOpen, hide]);

  // Over dialogs. Onboarding has no footer, and its Continue button is where
  // the card would be, so there it sits below the window's top bar.
  const position = footerShown ? "bottom-9" : "top-14";

  return (
    <div
      data-notices
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      className={`fixed ${position} end-4 z-[60] max-h-[60vh] w-80 divide-y divide-line overflow-y-auto rounded-lg border border-line bg-background text-xs text-ink-2 shadow-lg motion-safe:animate-rise`}
    >
      {children}
    </div>
  );
};

/**
 * The only place messages are drawn. It's mounted outside the app's screens, so
 * it also works during onboarding, and a toast opens into the panel in place:
 * they're this one card, showing some notices or all of them.
 */
export const NoticePanel: React.FC = () => {
  const { t } = useTranslation();
  const notices = useNoticeStore((s) => s.notices);
  const local = useNoticeStore((s) => s.local);
  const toasts = useNoticeStore((s) => s.toasts);
  const panelOpen = useNoticeStore((s) => s.panelOpen);
  const dismiss = useNoticeStore((s) => s.dismiss);
  const clearLocal = useNoticeStore((s) => s.clearLocal);
  const hide = useNoticeStore((s) => s.hide);
  // DanyWhere: the message whose report is open, by its code and source or
  // the window's fault.
  const [reportFor, setReportFor] = useState<NoticeAsked | null>(null);

  const isShown = (id: string) => panelOpen || toasts.includes(id);
  const inList = listed(notices);
  const rows: (NoticeRowProps & { id: string })[] = [
    ...local
      .filter((notice) => isShown(notice.id))
      .map(({ id, level, title, detail, action, fault }) => ({
        id,
        level,
        title,
        detail,
        action,
        // DanyWhere: a fault of the app only the window saw, by its name,
        // never its detail.
        onReport: fault
          ? () => {
              hide();
              setReportFor({ kind: "window", fault });
            }
          : undefined,
        onDismiss: () => clearLocal(id),
      })),
    ...notices
      .filter(
        (notice) =>
          toasts.includes(notice.source) ||
          (panelOpen && inList.includes(notice)),
      )
      .map((notice) => {
        const { explanation, action } = noticeDisplay(notice.code);
        // DanyWhere: the next step for the notice's detail (a failed
        // post-processing's reason), as on a notice from the frontend.
        const next = action?.(notice.detail) ?? null;
        return {
          id: notice.source,
          level: notice.level,
          title: t(noticeTitle(notice.code, notice.detail)),
          explanation: explanation?.(t, notice.detail) ?? undefined,
          detail: separateDetail(notice.code, notice.detail),
          action: next
            ? {
                label: noticeActionLabel(t, next),
                onClick: () => runNoticeAction(next),
              }
            : undefined,
          // DanyWhere: only a fault of the app (`NoticeCode::cause`), with
          // its code and source, never its detail.
          onReport:
            notice.cause === "app"
              ? () => {
                  hide();
                  setReportFor({
                    kind: "notice",
                    code: notice.code,
                    source: notice.source,
                  });
                }
              : undefined,
          // DanyWhere: the version put in DanyWhere's place restarts now
          // where the person asks (RestartNowButton).
          restartNow: notice.code === "PackageReplaced",
          onDismiss: () => dismiss(notice),
        };
      }),
  ];

  return (
    <>
      {/* Always mounted: a screen reader only announces changes to a live
          region that was already there. New toasts only: the open list is
          content to move through, not to read out. */}
      <div role="status" aria-atomic="true" className="sr-only">
        {rows
          .filter(({ id }) => toasts.includes(id))
          .flatMap(({ title, explanation, detail }) => [
            title,
            explanation,
            detail,
          ])
          .filter(Boolean)
          .map((line, index) => (
            <p key={index}>{line}</p>
          ))}
      </div>
      {rows.length > 0 && (
        <NoticeCard>
          {rows.map(({ id, ...row }) => (
            <NoticeRow key={id} {...row} />
          ))}
        </NoticeCard>
      )}
      {reportFor && (
        <ProblemReportDialog
          asked={reportFor}
          onClose={() => setReportFor(null)}
        />
      )}
    </>
  );
};
