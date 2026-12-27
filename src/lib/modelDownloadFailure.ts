import type { Translate } from "@/lib/displayNames";
import { downloadProblem } from "@/lib/postProcessSetup/localModel";

const KEY = "settings.postProcessing.setup.local";

/** Why a model's download failed, in plain words, as the notice of a speech
 * model's says it under its title and the local model's card after its own;
 * the backend's text where it is none of the known reasons. The log has the
 * backend's text either way. */
export const downloadFailureDetail = (t: Translate, error: string): string => {
  const problem = downloadProblem(error);
  switch (problem.kind) {
    case "corrupt":
      return t(`${KEY}.failedCorrupt`);
    case "connection":
      return t(`${KEY}.failedConnection`);
    case "server":
      return t(`${KEY}.failedServer`, { status: problem.status });
    case "disk_full":
      return t(`${KEY}.failedDiskFull`);
    case "other":
      return problem.error;
  }
};
