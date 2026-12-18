// DanyWhere: why a look for updates or an update's install failed, in the
// user's words. The updater plugin rejects with its error's text
// (tauri-plugin-updater 2.10.1, `error.rs`); this sorts it into the few
// reasons a user can act on.

import type { InstallFailure } from "@/bindings";

export type UpdateFailureReason =
  | "offline"
  | "stalled"
  | "server"
  | "platform"
  | "signature"
  | "passwordRefused"
  | "packageInstaller"
  | "diskFull"
  | "other";

export interface UpdateFailure {
  reason: UpdateFailureReason;
  /** The plugin's own text, for the log and the "other" sentence. */
  raw: string;
}

/** The text of whatever the plugin rejected with. */
export const failureText = (error: unknown): string => {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
};

// In the order they're tried: a missing platform's text also names the
// response, and a signature that doesn't decode also says "base64".
const REASONS: [UpdateFailureReason, RegExp][] = [
  ["platform", /was not found in the response `platforms` object/i],
  ["signature", /signature/i],
  [
    "offline",
    /error sending request|dns error|connect|timed out|timeout|network|connection/i,
  ],
  [
    "server",
    /valid release JSON|missing field|invalid type|expected .* at line|error decoding response body|status code/i,
  ],
];

export const describeUpdateFailure = (error: unknown): UpdateFailure => {
  const raw = failureText(error);
  const found = REASONS.find(([, pattern]) => pattern.test(raw));
  return { reason: found ? found[0] : "other", raw };
};

/**
 * A failed load or install as the backend tells it
 * (`danywhere_core::updates::install::InstallFailure`), in the same
 * reasons as a failed look.
 */
export const installFailure = (
  reason: InstallFailure,
  detail: string,
): UpdateFailure => ({
  reason: INSTALL_REASONS[reason],
  raw: detail,
});

const INSTALL_REASONS: Record<InstallFailure, UpdateFailureReason> = {
  offline: "offline",
  stalled: "stalled",
  server: "server",
  platform: "platform",
  signature: "signature",
  password_refused: "passwordRefused",
  package_installer: "packageInstaller",
  disk_full: "diskFull",
  other: "other",
};

/** The translation key of the sentence that names the reason. */
export const failureReasonKey = (reason: UpdateFailureReason): string =>
  `footer.updateFailureReason.${reason}`;
