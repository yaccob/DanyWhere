import React, { useState, useEffect } from "react";
import { getVersion } from "@tauri-apps/api/app";

import ModelSelector from "../model-selector";
import UpdateChecker from "../update-checker";
import NoticeChip from "./NoticeChip";
// DanyWhere: the user manual, in its window.
import ManualButton from "./ManualButton";
// DanyWhere: where a dictation is transcribed, beside the model.
import DictationPlace from "./DictationPlace";
// DanyWhere: the profile in use, which the settings' sidebar chooses too.
import ProfileInUse from "./ProfileInUse";
import TranscriptionStatus from "./TranscriptionStatus";
// DanyWhere: names a test build (Dev, NoAX) next to the version.
import VariantBadge from "../VariantBadge";

interface FooterProps {
  onShowHistory: () => void;
}

/** The main window's footer: one row, whatever stands in it. The line that
 * says where speech and text go and the model's name always keep 7 rem of
 * their text and share the room that is left with the profile in use, which
 * gives way to them down to a few letters; where there is none, first the
 * update's text is cut, then the notices' and the one of History's work. A
 * text that is cut shows whole when one points at it
 * (`scripts/check-window-fit-in-browser.ts` measures all of it). Below 640
 * px, where only larger text gets the window, those two give way as well, so
 * that nothing lies outside, and in a narrow one (App.css) the row breaks. */
const Footer: React.FC<FooterProps> = ({ onShowHistory }) => {
  const [version, setVersion] = useState("");

  useEffect(() => {
    const fetchVersion = async () => {
      try {
        const appVersion = await getVersion();
        setVersion(appVersion);
      } catch (error) {
        console.error("Failed to get app version:", error);
        setVersion("0.1.2");
      }
    };

    fetchVersion();
  }, []);

  return (
    <div data-footer="" className="w-full border-t border-line pt-3">
      <div className="flex items-center gap-4 narrow:flex-wrap max-[899px]:gap-1.5 text-xs px-4 max-[899px]:px-2.5 pb-3 text-ink-2">
        <ProfileInUse />
        <ModelSelector />
        <DictationPlace />
        <TranscriptionStatus onShowHistory={onShowHistory} />
        {/* Update Status */}
        <UpdateChecker />
        <div className="-ms-3 max-[899px]:-ms-0.5 flex shrink-0 items-center gap-1 whitespace-nowrap">
          <span className="max-[899px]:hidden">•</span>
          {/* eslint-disable-next-line i18next/no-literal-string */}
          <span>v{version}</span>
          <VariantBadge className="ms-1 text-[10px]" />
        </div>
        <ManualButton />
        <NoticeChip />
      </div>
    </div>
  );
};

export default Footer;
