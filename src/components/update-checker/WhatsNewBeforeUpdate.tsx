// DanyWhere: what is new, before the update (sketch, pictures 7 to 13 and
// 16 to 18): every version since the installed one, newest first; one
// alone open, several folded with their headings; the button that installs
// always visible below, without the focus when the view opens, so that no
// press of Enter installs by mistake. Escape and the cross are "Later".
// The last step follows how an update reaches this copy (`UpdateWay`).
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, ExternalLink } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Button";
import { Alert } from "../ui/Alert";
import { ProgressBar } from "../shared";
import { NotesFromNet } from "../whats-new/MarkdownContent";
import { useUpdateStore } from "@/stores/updateStore";
import { versionUnderWay } from "./install";
import { commands, type ShownVersion } from "@/bindings";
import { SOURCE_CODE_URL } from "@/lib/constants/branding";
import { copyTextTellingFailure } from "@/lib/clipboard";
import { arch, platform } from "@tauri-apps/plugin-os";
import { failureReasonKey, installFailure } from "./updateFailure";
import {
  PORTABLE_RELEASES_URL,
  resolvePortableInstallerUrl,
} from "./portableInstaller";

/** The command that updates a copy from Homebrew's cask, in DanyWhere's
 * own tap: the core's `updates::way::HOMEBREW_COMMAND`. */
export const HOMEBREW_COMMAND = "brew upgrade --cask yaccob/tap/danywhere";

/** Homebrew's copy installs itself, as the cask's `auto_updates true`
 * says the app does; whoever updates with Homebrew gets the command to
 * copy (what `brew upgrade` does after the app updated itself: the core's
 * `UpdateWay::Homebrew`). */
const HomebrewCommand: React.FC = () => {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <div className="space-y-1">
      <p className="text-xs text-ink-2">{t("updates.view.homebrew")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <code className="rounded bg-wash px-1.5 py-0.5 text-xs" dir="ltr">
          {HOMEBREW_COMMAND}
        </code>
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            void copyTextTellingFailure(HOMEBREW_COMMAND).then((outcome) =>
              setCopied(outcome === "copied"),
            )
          }
        >
          {copied
            ? t("updates.view.commandCopied")
            : t("updates.view.copyCommand")}
        </Button>
      </div>
    </div>
  );
};

/** A note's headings (its "## " lines), shown while it is folded. */
export const headingsOf = (markdown: string): string[] =>
  markdown
    .split("\n")
    .filter((line) => /^##\s/.test(line))
    .map((line) => line.replace(/^##\s+/, "").trim())
    .filter((line) => line !== "");

/** The page of a version among DanyWhere's releases. */
export const releasePageOf = (version: string) =>
  `${SOURCE_CODE_URL}/releases/tag/v${version.replace(/^v/i, "")}`;

/** A release's day in the app's language; the day as written where it
 * can't be read. */
const dayIn = (date: string, language: string): string => {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!match) return date;
  const day = new Date(
    Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3])),
  );
  try {
    return new Intl.DateTimeFormat(language, {
      dateStyle: "long",
      timeZone: "UTC",
    }).format(day);
  } catch {
    return date;
  }
};

/** The progress a screen reader hears: every 25 percent. */
const spokenStep = (percent: number | null) =>
  percent === null ? null : Math.floor(percent / 25) * 25;

const ReleasePageLink: React.FC<{ version: string }> = ({ version }) => {
  const { t } = useTranslation();
  const href = releasePageOf(version);
  return (
    <a
      href={href}
      onClick={(event) => {
        event.preventDefault();
        void openUrl(href).catch((error) =>
          console.error("Failed to open the release's page:", error),
        );
      }}
      className="inline-flex items-center gap-1 text-sm text-logo-primary underline"
    >
      {t("updates.view.openReleasePage", { version })}
      <ExternalLink
        className="h-3.5 w-3.5 rtl:-scale-x-100"
        aria-hidden="true"
      />
    </a>
  );
};

export const VersionEntry: React.FC<{
  entry: ShownVersion;
  folded: boolean;
  language: string;
}> = ({ entry, folded, language }) => {
  const { t } = useTranslation();
  const headings = folded ? headingsOf(entry.markdown) : [];
  return (
    <details
      open={!folded}
      className="group rounded-lg border border-line"
      data-version={entry.version}
    >
      <summary className="block cursor-pointer list-none px-3 py-2 hover:bg-wash focus-visible:outline-1 focus-visible:outline-logo-primary">
        <span className="flex flex-wrap items-baseline justify-between gap-x-3">
          <h3 className="text-sm font-semibold text-text">
            <span
              aria-hidden="true"
              className="me-1.5 inline-block text-ink-3 transition-transform group-open:rotate-90 rtl:-scale-x-100"
            >
              ›
            </span>
            {t("updates.view.version", { version: entry.version })}
          </h3>
          {entry.date && (
            <span className="text-xs text-ink-3">
              {dayIn(entry.date, language)}
            </span>
          )}
        </span>
        {headings.length > 0 && (
          <ul
            lang={entry.english_instead ? "en" : undefined}
            dir={entry.english_instead ? "ltr" : undefined}
            className="mt-1 list-disc space-y-0.5 ps-9 text-sm text-ink-2 group-open:hidden"
          >
            {headings.map((line, index) => (
              <li key={`${index}-${line}`}>{line}</li>
            ))}
          </ul>
        )}
      </summary>
      <div className="border-t border-line px-3 pb-3 pt-2">
        {entry.english_instead && (
          <p className="mb-2 text-xs text-ink-3">
            {t("updates.view.englishOnly")}
          </p>
        )}
        {/* English in a window from right to left keeps its own
            direction. */}
        <div
          lang={entry.english_instead ? "en" : undefined}
          dir={entry.english_instead ? "ltr" : undefined}
        >
          <NotesFromNet markdown={entry.markdown} />
        </div>
      </div>
    </details>
  );
};

const NotesBody: React.FC = () => {
  const { t, i18n } = useTranslation();
  const notes = useUpdateStore((s) => s.notes);
  const found = useUpdateStore((s) => s.found);
  const newerCame = useUpdateStore((s) => s.newerCame);
  const way = useUpdateStore((s) => s.way);
  const version = found?.version ?? "";

  const newer = newerCame && (
    <Alert variant="info" contained>
      {t("updates.view.newerCame", { version: newerCame })}
    </Alert>
  );

  if (notes.kind === "none" || notes.kind === "loading") {
    return (
      <div className="space-y-3 py-2">
        {newer}
        <p className="text-sm text-ink-2" role="status">
          {t("updates.view.loadingNotes")}
        </p>
      </div>
    );
  }
  if (notes.kind === "failed" || notes.shown.versions.length === 0) {
    const missing =
      notes.kind === "failed" ? notes.failure === "missing" : true;
    return (
      <div className="space-y-3 py-2">
        {newer}
        <p className="text-sm text-text">
          {missing
            ? t("updates.view.notesMissing", { version })
            : t("updates.view.notesUnavailable")}
        </p>
        {way !== "by_package_manager" && (
          <p className="text-sm text-ink-2">
            {t("updates.view.installAnyway")}
          </p>
        )}
        <ReleasePageLink version={version} />
      </div>
    );
  }
  const { versions, folded, newest_has_note } = notes.shown;
  return (
    <div className="w-full space-y-2">
      {newer}
      {!newest_has_note && (
        <div className="space-y-1 pb-1">
          <p className="text-sm text-ink-2">
            {t("updates.view.newestMissing", { version })}
          </p>
          <ReleasePageLink version={version} />
        </div>
      )}
      {versions.map((entry) => (
        <VersionEntry
          key={entry.version}
          entry={entry}
          folded={folded}
          language={i18n.language}
        />
      ))}
    </div>
  );
};

const ViewFooter: React.FC = () => {
  const { t } = useTranslation();
  const found = useUpdateStore((s) => s.found);
  const installed = useUpdateStore((s) => s.installed);
  const offer = useUpdateStore((s) => s.offer);
  const way = useUpdateStore((s) => s.way) ?? "installs_itself";
  const install = useUpdateStore((s) => s.install);
  const choose = useUpdateStore((s) => s.choose);
  const startInstall = useUpdateStore((s) => s.startInstall);
  const atNextStart = useUpdateStore((s) => s.atNextStart);
  const downloadInstaller = useUpdateStore((s) => s.downloadInstaller);
  // The version at work goes on where a look finds a newer one meanwhile,
  // so the sentences and buttons on it name that one.
  const underWay = useUpdateStore((s) => versionUnderWay(s.load));
  const version = underWay ?? found?.version ?? "";
  // The portable copy's button says what it does: DanyWhere's installer
  // for this system, or only the releases page where latest.json names
  // none of ours.
  const portableHasInstaller =
    way === "downloads_installer" &&
    !!found &&
    resolvePortableInstallerUrl(found.rawJson, platform(), arch()).url !==
      PORTABLE_RELEASES_URL;
  const remindOffered = !(offer?.version === version && offer.reminded);

  const skip = (
    <Button size="sm" variant="ghost" onClick={() => void choose("skip")}>
      {t("updates.view.skip")}
    </Button>
  );
  const later = (
    <Button size="sm" variant="secondary" onClick={() => void choose("later")}>
      {t("updates.view.later")}
    </Button>
  );
  const remind = remindOffered && (
    <Button
      size="sm"
      variant="secondary"
      onClick={() => void choose("remind_in_a_week")}
    >
      {t("updates.remind")}
    </Button>
  );

  // The two ways to install, the same wherever the view offers them.
  const nextStart = (
    <Button size="sm" variant="secondary" onClick={() => void atNextStart()}>
      {t("updates.view.atNextStart")}
    </Button>
  );
  const atOnce = (
    <Button size="sm" variant="primary" onClick={() => void startInstall()}>
      {t("updates.view.install", { version })}
    </Button>
  );

  if (install.kind === "loading") {
    const atQuit = install.when === "at_quit";
    const step = spokenStep(install.percent);
    return (
      <div className="w-full space-y-2">
        <div className="flex items-center gap-3">
          <span className="text-xs text-ink-2 tabular-nums" aria-hidden="true">
            {install.percent === null
              ? t("updates.view.loadingNoSize")
              : t("updates.view.loading", { percent: install.percent })}
          </span>
          <div className="min-w-0 flex-1">
            <ProgressBar
              progress={[{ id: "update", percentage: install.percent ?? 0 }]}
              size="large"
            />
          </div>
        </div>
        {/* Heard every 25 percent, not at each chunk. */}
        <p className="sr-only" aria-live="polite">
          {step === null
            ? t("updates.view.loadingNoSize")
            : t("updates.view.loading", { percent: step })}
        </p>
        <p className="text-xs text-ink-2">
          {atQuit
            ? t("updates.view.keepDictatingAtQuit", { version })
            : t("updates.view.keepDictating")}
        </p>
        <div className="flex justify-end">{atQuit ? atOnce : nextStart}</div>
      </div>
    );
  }
  if (install.kind === "waiting_for_dictation") {
    return (
      <div className="w-full space-y-2" aria-live="polite">
        <Alert variant="info" contained>
          {t("updates.view.waits")}
        </Alert>
        <div className="flex justify-end">{nextStart}</div>
      </div>
    );
  }
  if (install.kind === "installing") {
    return (
      <div className="w-full" aria-live="polite">
        <Alert variant="info" contained>
          {install.when === "at_quit"
            ? t("updates.view.installingAtQuit", { version })
            : t("updates.view.installing", { version })}
        </Alert>
      </div>
    );
  }
  if (install.kind === "at_quit") {
    // A version loaded for the Quit, also at an earlier run: installed
    // now on a press, without the net; a try that failed says why. Where a
    // newer one came out since, it waits until that one is chosen.
    const newer = install.version !== version;
    return (
      <div className="w-full space-y-2" aria-live="polite">
        <Alert variant="info" contained>
          {t("updates.view.atQuit", { version: install.version })}
          {install.failedBefore && (
            <>
              {" "}
              {t(
                failureReasonKey(
                  installFailure(install.failedBefore, "").reason,
                ),
                {
                  error: "",
                },
              )}
            </>
          )}
          {newer && <> {t("updates.view.newerCame", { version })}</>}
        </Alert>
        <div className="flex flex-wrap justify-end gap-2">
          {newer && nextStart}
          {atOnce}
        </div>
      </div>
    );
  }
  if (install.kind === "failed") {
    return (
      <div className="w-full space-y-2">
        <div role="alert">
          <Alert variant="error" contained>
            <span className="font-semibold">{t("updates.view.failed")}</span>{" "}
            {t(failureReasonKey(install.failure.reason), {
              error: install.failure.raw,
            })}{" "}
            {installed && t("updates.view.keepsRunning", { installed })}
          </Alert>
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          {later}
          {nextStart}
          {atOnce}
        </div>
      </div>
    );
  }

  if (way === "by_package_manager") {
    return (
      <div className="w-full space-y-2">
        <p className="text-xs text-ink-2">
          {t("updates.view.packageManager", { version })}
        </p>
        <div className="flex flex-wrap items-center justify-between gap-2">
          {skip}
          <Button
            size="sm"
            variant="secondary"
            onClick={() => void choose("later")}
          >
            {t("updates.view.gotIt")}
          </Button>
        </div>
      </div>
    );
  }
  if (way === "downloads_installer") {
    return (
      <div className="w-full space-y-2">
        <p className="text-xs text-ink-2">{t("updates.view.portable")}</p>
        <div className="flex flex-wrap items-center justify-between gap-2">
          {skip}
          <div className="flex flex-wrap gap-2">
            {remind}
            {later}
            <Button
              size="sm"
              variant="primary"
              onClick={() => void downloadInstaller()}
            >
              <span className="inline-flex items-center gap-1.5">
                <Download className="h-3.5 w-3.5" aria-hidden="true" />
                {portableHasInstaller
                  ? t("updates.view.downloadInstaller")
                  : t("updates.view.openReleases")}
              </span>
            </Button>
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="w-full space-y-2">
      {way === "installs_with_password" && (
        <p className="text-xs text-ink-2">{t("updates.view.password")}</p>
      )}
      {way === "homebrew" && <HomebrewCommand />}
      <p className="text-xs text-ink-2">
        {t("updates.view.choices", {
          atNextStart: t("updates.view.atNextStart"),
          later: t("updates.view.later"),
          version,
        })}
      </p>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {/* What puts it off, then the two ways to install. */}
        <div className="flex flex-wrap gap-2">
          {skip}
          {remind}
          {later}
        </div>
        <div className="ms-auto flex flex-wrap justify-end gap-2">
          {nextStart}
          {atOnce}
        </div>
      </div>
    </div>
  );
};

export const WhatsNewBeforeUpdate: React.FC = () => {
  const { t, i18n } = useTranslation();
  const viewOpen = useUpdateStore((s) => s.viewOpen);
  const found = useUpdateStore((s) => s.found);
  const installed = useUpdateStore((s) => s.installed);
  const notes = useUpdateStore((s) => s.notes);
  const loadNotes = useUpdateStore((s) => s.loadNotes);
  const closeView = useUpdateStore((s) => s.closeView);
  const seenRef = useRef<string | null>(null);

  useEffect(() => {
    if (viewOpen) void loadNotes(i18n.language);
  }, [viewOpen, found?.version, i18n.language, loadNotes]);

  // The news count as seen once the view showed them: they don't show
  // once more after the update. Only those shown: where the offered
  // version has no note yet, its news still come after the update.
  useEffect(() => {
    if (!viewOpen || notes.kind !== "shown") return;
    const newestShown = notes.shown.versions[0]?.version;
    if (!newestShown) return;
    if (seenRef.current === notes.version) return;
    seenRef.current = notes.version;
    const upTo = notes.shown.newest_has_note ? notes.version : newestShown;
    void commands.updateNewsSeen(upTo).then((stored) => {
      if (stored.status === "error") {
        console.error("Failed to note the news as seen:", stored.error);
      }
    });
  }, [viewOpen, notes]);

  if (!found) return null;
  const version = found.version;
  const shown = notes.kind === "shown" ? notes.shown.versions : [];
  const many = shown.length > 1;
  const title = many
    ? t("updates.view.titleMany", { installed: installed ?? "" })
    : t("updates.view.titleOne", { version });
  const description = installed
    ? many
      ? t("updates.view.descriptionMany", {
          count: shown.length,
          installed,
        })
      : t("updates.view.descriptionOne", { installed })
    : undefined;

  return (
    <Dialog
      open={viewOpen}
      title={title}
      description={description}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) void closeView();
      }}
      className="sm:max-w-xl"
      footer={<ViewFooter />}
    >
      <NotesBody />
    </Dialog>
  );
};
