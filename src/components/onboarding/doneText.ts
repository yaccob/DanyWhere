// DanyWhere: what the first setup's last screen ("You're all set") says
// the keys do, by what is so (review of the simple workflow, point 4):
// - "both": a tap of the practised combination ends with post-processing
//   and a hold of it inserts at once, and post-processing is set up;
// - "noSetup": the same keys, but post-processing was put off ("Later"),
//   so a tap inserts as dictated too;
// - "tap": only a tap can work (Wayland, where the desktop runs
//   `--toggle-transcription`, which inserts as dictated);
// - "old": keys of an installation from before the one combination (a
//   setup an older version began), which hold or tap to talk.
import type { AppSettings, EndKey } from "@/bindings";
import { endKeyPostProcesses } from "@/lib/endKeys";
import { identicalPress } from "@/lib/keyPress";
import { serverModelInUse } from "@/lib/postProcessSetup/serverModel";

export type DoneHow = "both" | "noSetup" | "tap" | "old";

/** The translation key of each sentence, after the one that says where
 * DanyWhere sits. */
export const DONE_HOW_KEY: Record<DoneHow, string> = {
  both: "onboarding.done.howBoth",
  noSetup: "onboarding.done.howNoSetup",
  tap: "onboarding.done.howTap",
  old: "onboarding.done.howOld",
};

export type DoneSettings = Partial<
  Pick<
    AppSettings,
    | "end_keys"
    | "hold_keys"
    | "post_process_mode"
    | "post_process_setup"
    | "server_post_processing"
    | "server_address"
    | "server_enabled"
    | "server_kind"
    | "sharplight_address"
  >
>;

const onKeys = (list: readonly EndKey[] | undefined, keys: string) =>
  list?.find((entry) => identicalPress(entry.shortcut, keys));

/** What the last screen says the practised `keys` do with `settings`;
 * `tapOnly`: holding can't work here. */
export const doneHow = (
  settings: DoneSettings,
  keys: string,
  tapOnly: boolean,
): DoneHow => {
  if (tapOnly) return "tap";
  const mode = settings.post_process_mode;
  const tapped = onKeys(settings.end_keys, keys);
  const held = onKeys(settings.hold_keys, keys);
  const oneCombination =
    !!tapped &&
    !!held &&
    endKeyPostProcesses(mode, tapped) &&
    !endKeyPostProcesses(mode, held);
  if (!oneCombination) return "old";
  const setUp =
    settings.post_process_setup?.finished === true ||
    serverModelInUse(settings) !== null;
  return setUp ? "both" : "noSetup";
};
