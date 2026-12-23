import React, { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  commands,
  type NoticeAsked,
  type ProblemReport as Report,
  type ReportField,
} from "@/bindings";
import { copyText } from "@/lib/clipboard";
import { outAtFirst, reportOut } from "./reportText";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { SettingContainer } from "../../ui/SettingContainer";

/**
 * DanyWhere: "Report a Problem" on the page About. The row opens a preview
 * of exactly the text that goes out, its lines made in the core once per
 * opening (`get_problem_report`, `danywhere_core::problem_report`), in
 * English as GitHub reads it; the window names each line in the person's
 * language and lets them take it out, joining what goes out itself
 * (`reportOut`), so a line taken out is out of the preview, the copy and
 * the address at once. Nothing leaves before they press "Open GitHub" or
 * "Copy". Once "Open GitHub" was pressed the address stays shown to be
 * copied, on every system: the opener says only whether a launcher started
 * (on Linux xdg-open, which ends without a word where no browser is set up),
 * never whether a browser came.
 */
export const ProblemReportRow: React.FC<{
  /** The place the window was asked for (`AboutSettings`). */
  asked?: { report?: true };
}> = ({ asked }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (asked?.report) setOpen(true);
  }, [asked]);

  return (
    <SettingContainer
      title={t("settings.about.problemReport.title")}
      description={t("settings.about.problemReport.description")}
      grouped={true}
    >
      <Button variant="secondary" size="md" onClick={() => setOpen(true)}>
        {t("settings.about.problemReport.button")}
      </Button>
      {open && <ProblemReportDialog onClose={() => setOpen(false)} />}
    </SettingContainer>
  );
};

/** What a report is asked for, without anything else a caller handed in. */
const onlyAsked = (asked: NoticeAsked | null): NoticeAsked | null => {
  if (!asked) return null;
  return asked.kind === "window"
    ? { kind: "window", fault: asked.fault }
    : { kind: "notice", code: asked.code, source: asked.source };
};

/**
 * The preview itself, also opened from a message's panel for a fault of the
 * app (`NoticePanel`): `asked` is that notice by its code and source, or the
 * fault only the window saw, which the report's line "Last notice" names
 * whatever came since; never its detail.
 */
export const ProblemReportDialog: React.FC<{
  onClose: () => void;
  asked?: NoticeAsked | null;
}> = ({ onClose, asked = null }) => {
  const { t } = useTranslation();
  // The message as it was when the preview opened, by its code and source
  // or its fault alone: a `Notice` passed in carries its detail, which
  // never goes.
  const [askedAtOpen] = useState<NoticeAsked | null>(() => onlyAsked(asked));
  const previewId = useId();
  const [report, setReport] = useState<Report | null>(null);
  const [failed, setFailed] = useState(false);
  // The lines taken out. The ref is what a press reads, so a press right
  // after a box, before React drew it, goes out without that line too.
  const [leftOut, setLeftOut] = useState<ReadonlySet<ReportField>>(new Set());
  const leftOutNow = useRef<ReadonlySet<ReportField>>(leftOut);
  const [status, setStatus] = useState("");
  // How "Open GitHub" went: the opener answered, or failed outright.
  const [launched, setLaunched] = useState<"answered" | "failed" | null>(null);

  React.useEffect(() => {
    let current = true;
    commands
      .getProblemReport(askedAtOpen)
      .then((next) => {
        if (!current) return;
        const out = outAtFirst(next);
        leftOutNow.current = out;
        setLeftOut(out);
        setReport(next);
      })
      .catch((error) => {
        console.error("The problem report couldn't be gathered:", error);
        if (current) setFailed(true);
      });
    return () => {
      current = false;
    };
  }, [askedAtOpen]);

  const toggle = (field: ReportField) => {
    const next = new Set(leftOutNow.current);
    if (next.has(field)) next.delete(field);
    else next.add(field);
    leftOutNow.current = next;
    setLeftOut(next);
    setStatus("");
  };

  const out = report ? reportOut(report, leftOut) : null;
  const outNow = () => (report ? reportOut(report, leftOutNow.current) : null);

  const copy = async (text: string, done: string) => {
    const copied = await copyText(text);
    // A refused copy said why itself, as a toast: said once.
    setStatus(
      copied === "copied"
        ? done
        : copied === "failed"
          ? t("settings.about.problemReport.copyFailed")
          : "",
    );
  };

  const openGitHub = async () => {
    const now = outNow();
    if (!now) return;
    try {
      await openUrl(now.address);
      setLaunched("answered");
    } catch (error) {
      console.error("No browser opened the report:", error);
      setLaunched("failed");
    }
  };

  const openLogFolder = async () => {
    const result = await commands.openLogDir();
    if (result.status === "error") {
      console.error("The log folder couldn't be opened:", result.error);
      setStatus(t("settings.about.problemReport.logFolderFailed"));
    }
  };

  const footer = (
    <div className="flex w-full flex-wrap items-center justify-end gap-2">
      <Button variant="secondary" size="md" onClick={onClose}>
        {t("settings.about.problemReport.cancel")}
      </Button>
      <Button
        variant="secondary"
        size="md"
        disabled={!report}
        onClick={() => {
          const now = outNow();
          if (now)
            void copy(now.text, t("settings.about.problemReport.copied"));
        }}
      >
        {t("settings.about.problemReport.copy")}
      </Button>
      <div className="flex flex-wrap items-center justify-end gap-2">
        <p className="text-sm font-medium text-text">
          {t("settings.about.problemReport.public")}
        </p>
        <Button
          variant="primary"
          size="md"
          disabled={!report}
          onClick={openGitHub}
        >
          {t("settings.about.problemReport.openGitHub")}
        </Button>
      </div>
    </div>
  );

  return (
    <Dialog
      open={true}
      onOpenChange={(next) => !next && onClose()}
      title={t("settings.about.problemReport.dialogTitle")}
      description={t("settings.about.problemReport.intro")}
      closeLabel={t("common.close")}
      footer={footer}
      className="max-w-xl"
    >
      <div className="space-y-4 text-sm">
        {!report && (
          <p className={failed ? "text-text" : "text-ink-2"}>
            {failed
              ? t("settings.about.problemReport.notGathered")
              : t("settings.about.problemReport.gathering")}
          </p>
        )}
        <fieldset className="space-y-1">
          <legend className="mb-1 font-medium text-text">
            {t("settings.about.problemReport.linesTitle")}
          </legend>
          {report?.lines.map((line) => (
            <label
              key={line.field}
              className="flex cursor-pointer items-start gap-2 rounded-md px-1 py-0.5 hover:bg-wash"
            >
              <input
                type="checkbox"
                className="mt-0.5 shrink-0"
                checked={!leftOut.has(line.field)}
                onChange={() => toggle(line.field)}
              />
              <span className="min-w-0">
                <span className="text-text">
                  {t(`settings.about.problemReport.fields.${line.field}`)}
                </span>{" "}
                <span
                  lang="en"
                  dir="ltr"
                  className={`break-words ${leftOut.has(line.field) ? "text-ink-3 line-through" : "text-ink-2"}`}
                >
                  {line.value}
                </span>
              </span>
            </label>
          ))}
        </fieldset>

        <div className="space-y-1">
          <h3 id={previewId} className="font-medium text-text">
            {t("settings.about.problemReport.previewTitle")}
          </h3>
          <pre
            role="region"
            aria-labelledby={previewId}
            lang="en"
            dir="ltr"
            tabIndex={0}
            className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-md border border-line bg-wash p-2 text-start font-mono text-xs text-text"
          >
            {out?.text ?? ""}
          </pre>
        </div>

        <div className="space-y-2">
          <p className="text-ink-2">{t("settings.about.problemReport.log")}</p>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void openLogFolder()}
          >
            {t("settings.about.problemReport.showLogFolder")}
          </Button>
        </div>

        <p className="text-ink-2">
          {t("settings.about.problemReport.noAccount")}
        </p>

        {launched !== null && out && (
          <div
            className={`space-y-2 rounded-md border p-2 ${launched === "failed" ? "border-warning bg-warning-wash" : "border-line"}`}
          >
            <p className="text-text">
              {launched === "failed"
                ? t("settings.about.problemReport.noBrowser")
                : t("settings.about.problemReport.ifNoBrowser")}
            </p>
            <div className="flex flex-wrap gap-2">
              <input
                data-not-a-draft
                type="text"
                readOnly
                dir="ltr"
                value={out.address}
                aria-label={t("settings.about.problemReport.addressLabel")}
                onFocus={(event) => event.currentTarget.select()}
                className="min-w-0 flex-1 rounded-md border border-line bg-background px-2 py-1 font-mono text-xs"
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                  copy(
                    out.address,
                    t("settings.about.problemReport.addressCopied"),
                  )
                }
              >
                {t("settings.about.problemReport.copyAddress")}
              </Button>
            </div>
          </div>
        )}

        <p role="status" aria-live="polite" className="min-h-5 text-ink-2">
          {status}
        </p>
      </div>
    </Dialog>
  );
};
