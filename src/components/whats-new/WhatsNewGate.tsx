// DanyWhere: the news once after an update (A230). Whoever didn't read them
// before it (an update by a package manager or Homebrew, the portable copy,
// an update from a version that had no view before the update, such as
// 0.11.0) sees every version since the old one, newest first, folded where
// there are several, from the notes inside the program, so without the
// network. Which versions is the backend's rule
// (`get_news_after_update`, `danywhere_core::updates::after_update`);
// closed, they count as seen up to the installed version.
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { commands, type UpdateNotesShown } from "@/bindings";
import { useSettings } from "../../hooks/useSettings";
import { Dialog } from "../ui";
import { VersionEntry } from "../update-checker/WhatsNewBeforeUpdate";
import { bundledNotes } from "./releaseNotes";

export const WhatsNewGate: React.FC = () => {
  const { settings, isLoading } = useSettings();
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const [installed, setInstalled] = useState<string | null>(null);
  const [news, setNews] = useState<UpdateNotesShown | null>(null);
  const dismissedRef = useRef<string | null>(null);
  // The backend's rule reads the setting itself; a change asks again.
  const wanted = settings?.news_after_update;
  const seen = settings?.whats_new_last_seen_version ?? "";
  const loaded = !isLoading && settings !== null;

  useEffect(() => {
    if (!loaded) {
      setNews(null);
      return;
    }
    let cancelled = false;
    void (async () => {
      try {
        const version = await getVersion();
        if (cancelled || dismissedRef.current === version) return;
        const shown = await commands.getNewsAfterUpdate(
          bundledNotes(),
          language,
        );
        // Closed while the answer was on its way: it stays closed.
        if (cancelled || dismissedRef.current === version) return;
        setInstalled(version);
        setNews(shown.versions.length > 0 ? shown : null);
      } catch (error) {
        console.error("Failed to find the news after the update:", error);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [loaded, wanted, seen, language]);

  if (!news || !installed) return null;

  const dismiss = () => {
    setNews(null);
    // Kept as seen once, however often it is closed.
    if (dismissedRef.current === installed) return;
    dismissedRef.current = installed;
    void commands
      .updateNewsSeen(installed)
      .catch((error) =>
        console.error("Failed to keep the news as seen:", error),
      );
  };
  const newest = news.versions[0].version;

  return (
    <Dialog
      open
      closeOnNavigation
      title={
        news.folded
          ? t("whatsNew.titleMany", { version: newest })
          : t("whatsNew.title", { version: newest })
      }
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) dismiss();
      }}
    >
      <div className="w-full space-y-2">
        {news.versions.map((entry) => (
          <VersionEntry
            key={entry.version}
            entry={entry}
            folded={news.folded}
            language={language}
          />
        ))}
      </div>
    </Dialog>
  );
};
