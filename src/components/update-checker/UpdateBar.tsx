// DanyWhere: the bar at the top of the page that announces a new version
// once (sketch, pictures 4 and 5). It is no dialog: it covers nothing and
// takes no focus. A screen reader hears it once, when it appears
// (role="status"); it is the first the Tab key reaches on the page.
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Bell, X } from "lucide-react";
import { Button } from "../ui/Button";
import { useUpdateStore } from "@/stores/updateStore";

/** How many versions lie between the installed one and the one offered,
 * where the notes say it; `null` before they are read or where they
 * couldn't be. */
const versionsSince = (
  notes: ReturnType<typeof useUpdateStore.getState>["notes"],
  version: string,
): number | null => {
  if (notes.kind !== "shown" || notes.version !== version) return null;
  const { versions, newest_has_note } = notes.shown;
  return versions.length + (newest_has_note ? 0 : 1);
};

export const UpdateBar: React.FC = () => {
  const { t, i18n } = useTranslation();
  const barVersion = useUpdateStore((s) => s.barVersion);
  const installed = useUpdateStore((s) => s.installed);
  const offer = useUpdateStore((s) => s.offer);
  const notes = useUpdateStore((s) => s.notes);
  const openView = useUpdateStore((s) => s.openView);
  const choose = useUpdateStore((s) => s.choose);
  const loadNotes = useUpdateStore((s) => s.loadNotes);
  const way = useUpdateStore((s) => s.way);

  // The count of versions between comes from the notes, which the view
  // needs anyway; asked only once a newer version was named.
  useEffect(() => {
    if (barVersion) void loadNotes(i18n.language);
  }, [barVersion, i18n.language, loadNotes]);

  if (!barVersion) return null;
  const count = versionsSince(notes, barVersion);
  const remindOffered = !(offer?.version === barVersion && offer.reminded);

  return (
    <section
      role="status"
      aria-label={t("updates.bar.name")}
      className="max-w-3xl w-full mx-auto rounded-lg border border-logo-primary bg-logo-primary/10 px-4 py-3"
    >
      <div className="flex items-start gap-3">
        <Bell
          className="mt-0.5 h-4 w-4 shrink-0 text-logo-primary"
          aria-hidden="true"
        />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-semibold text-text">
            {t("updates.bar.title", { version: barVersion })}
          </p>
          <p className="mt-0.5 text-sm text-ink-2">
            {installed && <>{t("updates.bar.youHave", { installed })} </>}
            {count !== null && count > 1 && (
              <>{t("updates.bar.versionsSince", { count })} </>
            )}
            {/* A copy the package manager keeps up to date can't be
                installed from here. */}
            {way !== "by_package_manager" && t("updates.bar.invitation")}
          </p>
          <div className="mt-2 flex flex-wrap gap-2">
            <Button size="sm" variant="primary" onClick={openView}>
              {t("updates.whatsNew")}
            </Button>
            {remindOffered && (
              <Button
                size="sm"
                variant="secondary"
                onClick={() => void choose("remind_in_a_week")}
              >
                {t("updates.remind")}
              </Button>
            )}
          </div>
        </div>
        <button
          type="button"
          aria-label={t("updates.bar.close")}
          title={t("updates.bar.close")}
          onClick={() => void choose("later")}
          className="shrink-0 rounded-md border border-transparent p-1 text-ink-3 hover:border-line hover:bg-wash focus-visible:border-logo-primary"
        >
          <X className="h-4 w-4" aria-hidden="true" />
        </button>
      </div>
    </section>
  );
};

/** The bar with the room around it, nothing where there is no bar. */
export const UpdateBarSlot: React.FC = () => {
  const barVersion = useUpdateStore((s) => s.barVersion);
  if (!barVersion) return null;
  return (
    <div className="shrink-0 px-4 pt-4">
      <UpdateBar />
    </div>
  );
};
