import React, { useState, useEffect } from "react";
import { getVersion } from "@tauri-apps/api/app";

import ModelSelector from "../model-selector";
import UpdateChecker from "../update-checker";
import NoticeChip from "./NoticeChip";
// DanyWhere: where a dictation is transcribed, beside the model.
import DictationPlace from "./DictationPlace";
import TranscriptionStatus from "./TranscriptionStatus";
// DanyWhere: names a test build (Dev, NoAX) next to the version.
import VariantBadge from "../VariantBadge";

interface FooterProps {
  onShowHistory: () => void;
}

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
      <div className="flex justify-between items-center gap-4 text-xs px-4 pb-3 text-ink-2">
        <div className="flex min-w-0 flex-1 items-center gap-4">
          <ModelSelector />
          <DictationPlace />
          <TranscriptionStatus onShowHistory={onShowHistory} />
        </div>

        <div className="flex shrink-0 items-center gap-3 whitespace-nowrap">
          {/* Update Status */}
          <div className="flex items-center gap-1">
            <UpdateChecker />
            <span>•</span>
            {/* eslint-disable-next-line i18next/no-literal-string */}
            <span>v{version}</span>
            <VariantBadge className="ms-1 text-[10px]" />
          </div>
          <NoticeChip />
        </div>
      </div>
    </div>
  );
};

export default Footer;
