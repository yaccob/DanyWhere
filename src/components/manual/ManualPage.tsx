import React, {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
import { noteUseOf } from "@/hooks/useWindowUseNote";
import { keepPage } from "@/lib/keepPage";
import { keepLastRead, lastRead } from "@/lib/lastRead";
import {
  SETTINGS_LINK,
  manualCandidates,
  manualLink,
  manualSlugOf,
  manualUrl,
} from "@/lib/manual";
import { linkSettings } from "@/lib/manualSettingsLinks";
import { locationOfKey } from "@/lib/navigation";
import { applyManualTheme } from "@/lib/utils/theme";
import { pressWindowKey } from "@/lib/windowKeys";
import { openLocation } from "@/stores/navigationRequestStore";

/** A place of the manual: a page by its slug (`MANUAL_PAGES`), the home page
 * by an empty one, and how far down it is scrolled. */
export interface ManualPlace {
  page: string;
  top: number;
}

/** What the window around the manual asks of it. */
export interface ManualFrame {
  /** Opens the manual's search with the cursor in it, and with `typed` where
   * something is to be looked for; whether it could. */
  search: (typed?: string) => boolean;
}

interface ManualPageProps {
  /** Shown whenever it is another one, the same page again too. */
  place: ManualPlace;
  /** Where it hands the window what it can ask. */
  api?: Ref<ManualFrame>;
}

/** Whether `doc` is a page of the manual, not the app's own index.html,
 * which the app's origin answers for a file the build lacks. */
const isManualPage = (doc: Document): boolean =>
  doc.querySelector('meta[name="generator"][content^="Starlight"]') !== null;

/** How often, and every how many ms, the search is looked at for its field,
 * which the manual's page makes once it has nothing else to do. */
const FIELD_LOOKS = 100;
const FIELD_LOOK_MS = 50;

/** Types `typed` into the manual's search, whose own script hears it. */
const typeInSearch = (search: Element, typed: string, looks = FIELD_LOOKS) => {
  const field = search.querySelector("input");
  if (field) {
    field.value = typed;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.focus();
  } else if (looks > 0)
    setTimeout(() => typeInSearch(search, typed, looks - 1), FIELD_LOOK_MS);
};

/** Opens the search of the manual's page in `view` (Starlight's, a dialog
 * behind its button), with `typed` in it if given; whether it has one. */
const openSearch = (
  view: Window | null | undefined,
  typed?: string,
): boolean => {
  const search = view?.document.querySelector("site-search");
  const button = search?.querySelector<HTMLElement>("button[data-open-modal]");
  if (!view || !search || !button) return false;
  view.focus();
  if (search.querySelector("dialog[open]")) {
    const field = search.querySelector("input");
    field?.focus();
    field?.select();
  } else button.click();
  if (typed !== undefined) typeInSearch(search, typed);
  return true;
};

/** What a click on a link in the manual's page `view` does
 * (`manualLink`): a page of the manual opens in the frame, even when the
 * link asks for a window of its own; a page of the settings shows in their
 * window; a website or e-mail address opens in the default browser or mail
 * program; anything else does nothing. */
const followLink = (event: MouseEvent, view: Window): void => {
  // Middle click opens a link, other buttons (the context menu) don't.
  if (event.type === "auxclick" && event.button !== 1) return;
  const target = event.target as Element | null;
  const anchor =
    typeof target?.closest === "function" ? target.closest("a[href]") : null;
  if (!anchor) return;
  let url: string;
  try {
    url = new URL(anchor.getAttribute("href") ?? "", view.document.baseURI)
      .href;
  } catch {
    event.preventDefault();
    return;
  }
  const link = manualLink(url, window.location.href);
  if (link === "manual") {
    const opensIn = anchor.getAttribute("target") ?? "";
    const elsewhere =
      event.type === "auxclick" ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      (opensIn !== "" && opensIn !== "_self");
    if (elsewhere) {
      event.preventDefault();
      view.location.assign(url);
    }
    return;
  }
  event.preventDefault();
  if (link === "settings") {
    const place = locationOfKey(url.slice(SETTINGS_LINK.length));
    if (place) openLocation(place);
    return;
  }
  if (link === "external") {
    openUrl(url).catch((error) =>
      console.warn(`Failed to open ${url} from the manual:`, error),
    );
  }
};

/** How long the page has to come to rest before the spot is kept. */
const KEPT_AFTER_MS = 200;

/**
 * DanyWhere: the user manual, a frame across the whole window with the
 * manual's page in the interface's language (`manualUrl`), its chapters and
 * its search. The manual is served from the app's own origin, so the window
 * can reach into the frame: it decides each click on a link there
 * (`followLink`), makes the paths to a setting links (`linkSettings`), hears
 * the window's own keys pressed in it, which never reach the window around a
 * frame, keeps "Reload" out of it (`keepPage`) and where one reads
 * (`lastRead`), and brings the page on screen into a new Application Theme. A page the build lacks gives way to its
 * language's home page, then the English one (`manualCandidates`); a build
 * without the manual says so.
 */
export const ManualPage: React.FC<ManualPageProps> = ({ place, api }) => {
  const { t, i18n } = useTranslation();
  const osType = useOsType();
  const { settings } = useSettings();
  const theme = settings?.theme ?? "system";
  const frame = useRef<HTMLIFrameElement>(null);

  // What the frame was sent to, in which language, which of its candidates
  // it is at, and how many frames went before it.
  const [sent, setSent] = useState({
    asked: place,
    place,
    language: i18n.language,
    index: 0,
    frame: 0,
  });
  const candidates = manualCandidates(sent.language, sent.place.page);
  // The place whose page came, and was scrolled to its spot: only its first
  // page begins there.
  const came = useRef<ManualPlace | null>(null);
  useEffect(() => {
    if (sent.asked !== place) {
      // The frame's address already, but whoever read on is elsewhere by
      // now: a frame of its own goes there again.
      const again =
        candidates[sent.index] === manualUrl(i18n.language, place.page);
      setSent({
        asked: place,
        place,
        language: i18n.language,
        index: 0,
        frame: sent.frame + (again ? 1 : 0),
      });
    } else if (manualUrl(sent.language) !== manualUrl(i18n.language)) {
      // The interface's language changed: the page read, in the new one, or
      // the one still on its way; the window begins in English until the
      // settings said the language.
      setSent({
        asked: place,
        place:
          came.current === sent.place
            ? { page: lastRead().page, top: 0 }
            : sent.place,
        language: i18n.language,
        index: 0,
        frame: sent.frame,
      });
    }
  }, [place, sent, candidates, i18n.language]);

  // The search was asked for before the page with it was there.
  const searchDue = useRef<{ typed?: string } | null>(null);
  useImperativeHandle(api, () => ({
    search: (typed) => {
      if (openSearch(frame.current?.contentWindow, typed)) return true;
      searchDue.current =
        came.current !== sent.place && sent.index < candidates.length
          ? { typed }
          : null;
      return searchDue.current !== null;
    },
  }));

  useEffect(() => {
    const doc = frame.current?.contentDocument;
    if (doc && isManualPage(doc)) applyManualTheme(doc, theme);
  }, [theme]);

  const onLoad = () => {
    const view = frame.current?.contentWindow;
    const doc = frame.current?.contentDocument;
    // Another origin's page can't be reached; links never lead to one.
    if (!view || !doc || view.location.protocol === "about:") return;
    if (!isManualPage(doc)) {
      setSent({ ...sent, index: sent.index + 1 });
      return;
    }
    const follow = (event: MouseEvent) => followLink(event, view);
    doc.addEventListener("click", follow, true);
    doc.addEventListener("auxclick", follow, true);
    doc.addEventListener(
      "keydown",
      (event) => pressWindowKey(event, osType, true, () => openSearch(view)),
      true,
    );
    // "Reload" in the frame would load the whole window anew.
    keepPage(doc, osType, { goesBack: true });
    noteUseOf(doc);
    linkSettings(doc, i18n.getFixedT(doc.documentElement.lang || "en"));

    if (came.current !== sent.place) {
      came.current = sent.place;
      if (sent.place.top > 0) view.scrollTo(0, sent.place.top);
    }
    const keep = () => {
      const page = manualSlugOf(view.location.href);
      if (page !== null) keepLastRead({ page, top: view.scrollY });
    };
    keep();
    let resting: ReturnType<typeof setTimeout> | undefined;
    view.addEventListener("scroll", () => {
      clearTimeout(resting);
      resting = setTimeout(keep, KEPT_AFTER_MS);
    });
    // The arrow keys and Space scroll at once.
    if (document.activeElement === document.body) view.focus();
    if (searchDue.current) {
      const { typed } = searchDue.current;
      searchDue.current = null;
      openSearch(view, typed);
    }
  };

  if (sent.index >= candidates.length) {
    return (
      <p className="mx-auto w-full max-w-3xl flex-1 p-4 text-sm text-ink-3">
        {t("manual.unavailable")}
      </p>
    );
  }
  return (
    <iframe
      key={sent.frame}
      ref={frame}
      src={candidates[sent.index]}
      title={t("sidebar.manual")}
      onLoad={onLoad}
      className="block min-h-0 w-full flex-1 border-0"
    />
  );
};
