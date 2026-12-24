/**
 * DanyWhere: how large each window shows its page, as the backend keeps it
 * (`danywhere_core::window_zoom`): the web view lays the page out anew, so
 * nothing here or on a page counts with the size. On Windows and Linux a
 * window hears its keys itself (`windowKeys.ts`), on macOS the menu bar has
 * them.
 */
import type { WindowZoom } from "@/bindings";
import { formatKeyCombination, type OSType } from "./utils/keyboard";

/** The sizes there are, in percent; a test of `window_zoom.rs` holds them to
 * its own. */
export const WINDOW_SIZES = [85, 100, 115, 125, 150, 175, 200];

/** The size of the window `label` in percent. */
export const sizeOf = (zoom: WindowZoom | undefined, label: string): number =>
  zoom?.windows?.[label] ?? zoom?.last ?? 100;

/** How much of a page `wide` pixels wide the settings' sidebar takes beside
 * what the page shows: nothing where it opens over it (`Sidebar.tsx`). */
export const sidebarIn = (wide: number): number =>
  wide < 720 ? 0 : wide < 900 ? 208 : 240;

/** The keys, as the system writes them. */
export const sizeKeys = (
  os: OSType,
  t: Parameters<typeof formatKeyCombination>[2],
): { larger: string; smaller: string; normal: string } => {
  const normal = formatKeyCombination(
    os === "macos" ? "command+0" : "ctrl+0",
    os,
    t,
  );
  const held = normal.slice(0, -1);
  return { larger: `${held}+`, smaller: `${held}−`, normal };
};
