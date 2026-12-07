import React from "react";
import { X } from "lucide-react";

interface StopDownloadButtonProps {
  /** What it stops, for the tooltip and assistive tech. */
  label: string;
  onClick: () => void;
}

/** The small X that stops a download at the end of a settings row. */
export const StopDownloadButton: React.FC<StopDownloadButtonProps> = ({
  label,
  onClick,
}) => (
  <button
    type="button"
    onClick={onClick}
    title={label}
    aria-label={label}
    className="grid size-[20px] cursor-pointer place-items-center rounded-[6px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
  >
    <X className="size-[13px]" aria-hidden="true" />
  </button>
);
