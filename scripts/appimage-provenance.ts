// scripts/appimage-provenance.ts — Where the AppImage's library list comes from
//
// licenses/appimage-libraries.json is made from the AppImages of one build.
// The notices (scripts/licenses.ts) say which, so that a reader knows what the
// list describes; src-tauri/src/license_notices.rs checks that they do.

/** A workflow run on GitHub that built the AppImages the list was made from. */
export interface AppImageWorkflowBuild {
  workflow: string;
  run: number;
  commit: string;
}

/** A build on the project's own build machines (since 0.9.9 the release's
 * AppImages come from there): the Linux release recipe's run per
 * architecture, by its id, and the commit it built. */
export interface AppImageOwnBuild {
  runs: Record<string, string>;
  commit: string;
}

/** The build the list was made from, when no release published its AppImages. */
export type AppImageBuild = AppImageWorkflowBuild | AppImageOwnBuild;

/** Which build made the AppImages the list was made from. */
function madeFrom(release: string, build?: AppImageBuild): string {
  if (!build) return `the AppImages of DanyWhere ${release}`;
  const commit = build.commit.slice(0, 8);
  if ("runs" in build) {
    const runs = Object.keys(build.runs)
      .sort()
      .map((arch) => `run ${build.runs[arch]} for ${arch}`)
      .join(" and ");
    return `AppImages that a test build of DanyWhere ${release} produced on the project's own build machines (${runs} of its Linux release recipe, at commit ${commit})`;
  }
  return `AppImages that a test build of DanyWhere ${release} produced (run ${build.run} of the workflow "${build.workflow}" in DanyWhere's repository on GitHub, at commit ${commit})`;
}

/** The sentence of the notices that says which AppImages the list was made
 * from: a release's, or the ones a build made before the release whose
 * AppImages it describes. An AppImage built at another time or on another
 * machine may hold other updates, older ones too: 0.9.9's held older krb5 and
 * ncurses than the list, made from a build on GitHub's runner. */
export function appImageListSentence(
  release: string,
  build?: AppImageBuild,
): string {
  return `This list was made from ${madeFrom(release, build)}; an AppImage built at another time or on another machine may hold other Ubuntu updates of the same packages until the list is made again.`;
}
