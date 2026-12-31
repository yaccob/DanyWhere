// The download links into the release `stable`, for the checks of the README
// (scripts/check-version.ts) and of the manual and the app
// (scripts/manual-download-links.test.ts).
//
// The release order refills `stable` on every release under ten fixed names,
// so a link into it always hands out the newest version. The release
// `current` is immutable since 2026-12-01 and stays at 0.7.2 for good.

/** The ten fixed names the release `stable` holds. */
const FIXED_NAMES = new Set([
  "DanyWhere-mac-apple-silicon.dmg",
  "DanyWhere-mac-intel.dmg",
  "DanyWhere-windows-x64-setup.exe",
  "DanyWhere-windows-arm64-setup.exe",
  "DanyWhere-linux-x64.deb",
  "DanyWhere-linux-arm64.deb",
  "DanyWhere-linux-x64.rpm",
  "DanyWhere-linux-arm64.rpm",
  "DanyWhere-linux-x64.AppImage",
  "DanyWhere-linux-arm64.AppImage",
]);

const LINK =
  /https:\/\/github\.com\/yaccob\/DanyWhere\/releases\/download\/([^/\s)]+)\/([^\s)"'>]+)/g;

interface Link {
  file: string;
  tag: string;
  name: string;
}

/** Every download link into DanyWhere's releases in the given text. */
export function downloadLinks(file: string, text: string): Link[] {
  return [...text.matchAll(LINK)].map((m) => ({ file, tag: m[1], name: m[2] }));
}

/** What is wrong with a link, or null when it leads to the newest version. */
export function problem(link: Link): string | null {
  if (link.tag !== "stable") {
    return `${link.file}: ${link.tag}/${link.name} does not point into the release stable`;
  }
  if (!FIXED_NAMES.has(link.name)) {
    return `${link.file}: stable/${link.name} is not one of stable's fixed names`;
  }
  return null;
}
