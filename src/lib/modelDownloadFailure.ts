import type { Translate } from "@/lib/displayNames";
import { downloadProblem } from "@/lib/postProcessSetup/localModel";

/** What the notice of a speech model's failed download says under its
 * title: a file that didn't match what the catalog pins (and was deleted)
 * in the words the local model's card uses, any other failure as the
 * backend's text. */
export const downloadFailureDetail = (t: Translate, error: string): string =>
  downloadProblem(error).kind === "corrupt"
    ? t("settings.postProcessing.setup.local.failedCorrupt")
    : error;
