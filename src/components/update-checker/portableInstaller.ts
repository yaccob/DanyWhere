// Portable installs can't self-update in place (no installer, and Windows won't
// let a running exe replace itself). Instead of dumping the user on the releases
// page to hand-pick one of ~27 assets, deep-link the NSIS setup.exe for their
// platform and architecture.
//
// The URL comes straight out of the updater manifest (`Update.rawJson`) rather
// than being rebuilt from the bundler's file-naming convention: it stays correct
// if asset names or the repo slug change, and it points at the immutable
// `releases/download/v<version>/…` tag URL instead of a moving `latest` link.

import { SOURCE_CODE_URL } from "@/lib/constants/branding";

// DanyWhere's own releases page; `latest` is the newest release, never the
// release `current` that only holds stable download names.
export const PORTABLE_RELEASES_URL = `${SOURCE_CODE_URL}/releases/latest`;

/** Where every address the button may open begins. */
const OWN_RELEASES = new URL(`${SOURCE_CODE_URL}/releases/`);

/**
 * Whether `address` is a page of DanyWhere's own releases, and nothing that
 * merely looks like one.
 *
 * latest.json isn't signed, only the packages are, so whoever can change it
 * or the way to it could name any page. The address is compared as a parsed
 * URL: `https:`, the host without a user part or a port, a path below
 * `/<owner>/<repository>/releases/`, no query and no fragment. It must
 * also be written exactly as it parses: an address the parser would have to
 * change first (dot segments, `%2e%2e`, a backslash, a host in capitals, a
 * port written out) isn't taken, and neither is an encoded dot, slash or
 * backslash, which a server might decode once more.
 */
export function isOwnReleaseUrl(address: unknown): boolean {
  if (typeof address !== "string" || address === "") return false;
  let url: URL;
  try {
    url = new URL(address);
  } catch {
    return false;
  }
  return (
    url.href === address &&
    url.protocol === OWN_RELEASES.protocol &&
    url.username === "" &&
    url.password === "" &&
    url.host === OWN_RELEASES.host &&
    url.port === "" &&
    url.pathname.startsWith(OWN_RELEASES.pathname) &&
    url.pathname.length > OWN_RELEASES.pathname.length &&
    !/%(2e|2f|5c)/i.test(url.pathname) &&
    !url.pathname
      .split("/")
      .some((segment) => segment === ".." || segment === ".") &&
    url.search === "" &&
    url.hash === ""
  );
}

/** What the portable update's button opens. */
export interface PortableInstaller {
  /** An address of DanyWhere's own releases. */
  url: string;
  /**
   * The manifest named an installer at an address that isn't DanyWhere's
   * ({@link isOwnReleaseUrl}); `url` is the releases page instead.
   */
  notOurs: boolean;
}

const RELEASES_PAGE: PortableInstaller = {
  url: PORTABLE_RELEASES_URL,
  notOurs: false,
};

/**
 * Pick the NSIS installer URL for the running target out of the update manifest.
 * Falls back to the generic releases page whenever there is no matching entry —
 * e.g. a portable install on a platform DanyWhere ships no NSIS bundle for —
 * and when the entry's address isn't one of DanyWhere's releases
 * ({@link isOwnReleaseUrl}), which `notOurs` then says.
 *
 * @param rawJson `Update.rawJson`, the deserialized `latest.json` manifest
 * @param platformName value from `@tauri-apps/plugin-os` `platform()`
 * @param archName value from `@tauri-apps/plugin-os` `arch()` ("x86_64", "aarch64")
 */
export function resolvePortableInstallerUrl(
  rawJson: Record<string, unknown> | undefined,
  platformName: string,
  archName: string,
): PortableInstaller {
  // NSIS is a Windows-only bundle; nothing else has an installer to link to.
  if (platformName !== "windows") return RELEASES_PAGE;

  const platforms = rawJson?.platforms;
  if (!platforms || typeof platforms !== "object") return RELEASES_PAGE;

  const entry = (platforms as Record<string, unknown>)[
    `windows-${archName}-nsis`
  ];
  if (!entry || typeof entry !== "object") return RELEASES_PAGE;

  const url = (entry as Record<string, unknown>).url;
  if (url === undefined) return RELEASES_PAGE;
  return isOwnReleaseUrl(url)
    ? { url: url as string, notOurs: false }
    : { url: PORTABLE_RELEASES_URL, notOurs: true };
}
