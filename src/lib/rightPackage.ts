// DanyWhere: the package for this computer's processor, where the app runs
// in the one for another (`danywhere_core::package_fit`, the command
// `get_right_package`, the notice `WrongPackage`): what it says and where
// its download is. The links lead into the release `stable`, whose fixed
// names the manual's getting-started page names too
// (scripts/manual-download-links.test.ts checks both).
import type { RightPackage } from "@/bindings";

/** The newest release's download of each right package. */
export const RIGHT_PACKAGE_DOWNLOAD: Record<RightPackage, string> = {
  mac_apple_silicon:
    "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-mac-apple-silicon.dmg",
  windows_arm64:
    "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-windows-arm64-setup.exe",
};

/** A notice's detail as a right package's id, or null. */
export const rightPackageOf = (
  detail: string | null | undefined,
): RightPackage | null =>
  detail === "mac_apple_silicon" || detail === "windows_arm64" ? detail : null;

/** The key of the sentence that says which package runs and which is
 * right. */
export const wrongPackageSentenceKey = (right: RightPackage): string =>
  `wrongPackage.${right}`;
