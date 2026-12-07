import React from "react";
import { ProgressRing } from "./ProgressRing";

interface DownloadRingProps {
  /** The download is done and being checked: a full ring that pulses. */
  checking: boolean;
  /** 0–100, while it downloads. */
  percent: number;
  size: number;
}

/** A model download as a ring: how far it is, then that it is checked. */
export const DownloadRing: React.FC<DownloadRingProps> = ({
  checking,
  percent,
  size,
}) => (
  <span className={checking ? "grid animate-pulse" : "grid"}>
    <ProgressRing size={size} value={checking ? 1 : percent / 100} />
  </span>
);
