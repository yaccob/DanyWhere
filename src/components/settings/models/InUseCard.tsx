import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { ModelPlaces } from "@/bindings";
import { lineText } from "@/lib/dictationLine";
import { useWorksNow } from "./modelPlaces";

interface InUseCardProps {
  places: ModelPlaces;
  /** The chosen model's shown name; `null` while none is chosen. */
  model: string | null;
  /** Why the line is as it is, where the page knows more than the line:
   * the sentence about the processor on a computer that runs no speech
   * models. */
  reason: string | null;
}

/**
 * DanyWhere: at the top of the page Models, which speech model works now
 * and where (the user's words of 2026-12-16, proposal A): the model in
 * bold, "In use", or "Chosen" where nothing transcribes with it now; below
 * it exactly the footer's line (`lib/dictationLine`, one function for the
 * tray, the footer and this card); then the reason, where there is one:
 * the server doesn't offer the model, or this computer runs no speech
 * models. It leads nowhere: a model of the server is chosen in the list
 * below, and the footer's line leads to the page Server. A named region,
 * and its warnings carry ⚠ as text.
 */
export const InUseCard: React.FC<InUseCardProps> = ({
  places,
  model,
  reason,
}) => {
  const { t } = useTranslation();
  const titleId = useId();
  const works = useWorksNow();
  const line = places.place ? lineText(places.place, places.text_to, t) : null;
  const why =
    reason ?? (places.not_offered ? t("settings.models.notOfferedHere") : null);
  if (!model && !line && !why) return null;
  const title = model
    ? t(works ? "settings.models.inUse" : "settings.models.chosen", { model })
    : null;
  return (
    <section
      role="region"
      aria-labelledby={title ? titleId : undefined}
      aria-label={title ? undefined : (line ?? why ?? undefined)}
      className="rounded-lg border border-line-strong px-3 py-2.5"
    >
      {title && (
        <p id={titleId} className="text-sm font-semibold leading-5">
          {title}
        </p>
      )}
      {line && <p className="text-sm leading-5 text-ink-2">{line}</p>}
      {why && <p className="text-sm leading-5 text-ink-2">{why}</p>}
    </section>
  );
};
