import React, { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

type ModelStatus =
  | "ready"
  | "loading"
  | "downloading"
  | "verifying"
  | "error"
  | "unloaded"
  | "none";

interface ModelStatusButtonProps {
  status: ModelStatus;
  displayText: string;
  isDropdownOpen: boolean;
  /** Ready, and transcribing in the background. */
  busy?: boolean;
  onClick: () => void;
  className?: string;
}

const ModelStatusButton: React.FC<ModelStatusButtonProps> = ({
  status,
  displayText,
  isDropdownOpen,
  busy = false,
  onClick,
  className = "",
}) => {
  const { t } = useTranslation();
  const wordsId = useId();
  // DanyWhere: the state in words, for a screen reader, which the dot's
  // colour says to the eye only: the texts the footer has for the states,
  // and where the shown text says the state itself (loading, a download,
  // a check), that text.
  const words = (() => {
    switch (status) {
      case "ready":
        return t("modelSelector.modelReady");
      case "unloaded":
        return t("modelSelector.modelUnloaded");
      case "error":
        return t("modelSelector.modelError");
      case "none":
        return t("modelSelector.noModelDownloadRequired");
      default:
        return displayText;
    }
  })();
  // What the live region says: a change of the state or its words, but a
  // download only as it starts, not each percent.
  const [said, setSaid] = useState(words);
  const [saidStatus, setSaidStatus] = useState(status);
  useEffect(() => {
    if (status === saidStatus && (status === "downloading" || words === said))
      return;
    setSaid(words);
    setSaidStatus(status);
  }, [status, words, said, saidStatus]);

  const getStatusColor = (status: ModelStatus): string => {
    switch (status) {
      case "ready":
        return busy
          ? "bg-moss animate-pulse motion-reduce:animate-none"
          : "bg-moss";
      case "loading":
        return "bg-warning animate-pulse";
      case "downloading":
        return "bg-logo-primary animate-pulse";
      case "verifying":
        return "bg-background-ui animate-pulse";
      case "error":
        return "bg-error";
      case "unloaded":
        return "bg-ink-3";
      case "none":
        return "bg-error";
      default:
        return "bg-ink-3";
    }
  };

  return (
    <>
      <button
        onClick={onClick}
        className={`flex max-w-full items-center gap-2 hover:text-text transition-colors ${className}`}
        title={displayText}
        aria-describedby={wordsId}
        aria-expanded={isDropdownOpen}
      >
        <div
          aria-hidden="true"
          className={`w-2 h-2 shrink-0 rounded-full ${getStatusColor(status)}`}
        />
        <span data-keeps-width="" className="max-w-64 truncate">
          {displayText}
        </span>
        <svg
          aria-hidden="true"
          className={`w-3 h-3 shrink-0 transition-transform ${isDropdownOpen ? "rotate-180" : ""}`}
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth={2}
            d="M19 9l-7 7-7-7"
          />
        </svg>
      </button>
      <span id={wordsId} role="status" aria-live="polite" className="sr-only">
        {said}
      </span>
    </>
  );
};

export default ModelStatusButton;
