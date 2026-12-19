import type { ShortcutsFailure, WindowFault } from "@/bindings";
import type { NotifyCause } from "@/stores/noticeStore";

/**
 * DanyWhere: whose a failure of the shortcuts is, by the kind the backend
 * gave it (`notices::ShortcutsFailure`): a thread that didn't answer in time
 * or a keyboard the system keeps from DanyWhere is the person's, anything
 * else the app's, reported as `fault`.
 */
export const causeOf = (
  failure: ShortcutsFailure,
  fault: WindowFault = "KeyFieldNotListening",
): NotifyCause => (failure.cause === "app" ? { app: fault } : "person");

/** DanyWhere: a command that broke off without the backend's answer, as a
 * failure of the app's. */
export const brokeOff = (error: unknown): ShortcutsFailure => ({
  kind: "other",
  message: String(error),
  cause: "app",
});
