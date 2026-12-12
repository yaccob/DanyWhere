import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { commands, events, type DictationPlace as Place } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { openLocation } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";

/** The line for `place`: the tray's own texts, so both say the same. */
const placeText = (place: Place, t: TFunction): string => {
  switch (place.kind) {
    case "danywhere_server":
      return t("tray.dictationOnDanywhereServer");
    case "server":
      return t("tray.serverTranscribes", { server: place.name });
    case "local":
      return t("tray.dictationLocal", { model: place.model });
    case "local_server_not_connected":
      return t("tray.serverNotConnectedLocal", { model: place.model });
    case "server_does_not_offer_no_files":
      return t("tray.serverDoesNotOfferNoFiles", { model: place.model });
    case "server_not_connected_no_files":
      return t("tray.serverNotConnectedNoFiles");
    case "no_server_no_files":
      return t("tray.noServerNoFiles", { model: place.model });
  }
};

/**
 * DanyWhere: where a dictation with the selected model is transcribed now,
 * the same line as the tray's (`danywhere_core::dictation_place`; user,
 * 2026-12-12, 298 b, point 3), beside the model in the footer, so it is
 * seen without looking for it. The window asks when it opens and when the
 * model it shows changes; every other change (the server's link, a
 * download, the settings) the backend tells as `DictationPlaceChanged`. A
 * click opens the page Server, as the tray's line does.
 */
const DictationPlace: React.FC = () => {
  const { t } = useTranslation();
  const [place, setPlace] = useState<Place | null>(null);
  const currentModel = useModelStore((store) => store.currentModel);
  // Counts what the backend told, so an answer asked for before a newer
  // event doesn't take that event's place.
  const told = useRef(0);

  useEffect(() => {
    let current = true;
    const toldBefore = told.current;
    commands
      .getDictationPlace()
      .then((now) => {
        if (current && told.current === toldBefore) setPlace(now);
      })
      // Without an answer the line keeps what it said.
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [currentModel]);

  useEffect(() => {
    const stop = events.dictationPlaceChanged.listen(({ payload }) => {
      told.current += 1;
      setPlace(payload.place);
    });
    return () => {
      stop.then((unlisten) => unlisten());
    };
  }, []);

  if (!place) return null;
  const text = placeText(place, t);
  return (
    <button
      type="button"
      onClick={() => openLocation(SERVER_PAGE)}
      title={text}
      className="min-w-0 max-w-[22rem] cursor-pointer truncate text-ink-3 transition-colors hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
    >
      {text}
    </button>
  );
};

export default DictationPlace;
