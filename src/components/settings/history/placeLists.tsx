// DanyWhere: the lists of the apps and the windows History has, as the
// fields above it and the one at an entry offer them (`history_places.rs`):
// read anew each time a list opens, the one used last first, two apps of one
// name with their ids.
import React from "react";
import { AppWindow, FileAudio, PanelTop } from "lucide-react";
import { commands, type ChosenApp } from "@/bindings";
import type { ComboboxOption } from "../../ui/Combobox";
import type { AppChoice, WindowChoice } from "./historySearch";
import { appId, idsToTell, windowId, windowName } from "./placeChoice";

export const APP_ICON = <AppWindow width={13} height={13} />;
export const WINDOW_ICON = <PanelTop width={13} height={13} />;
export const FILE_ICON = <FileAudio width={13} height={13} />;

/** What the lists hold: the known app or window beside what is shown. */
export type AppOption = ComboboxOption & { choice: AppChoice };
export type WindowOption = ComboboxOption & { choice: WindowChoice };

/** The apps. */
export const loadAppOptions = async (): Promise<AppOption[]> => {
  const result = await commands.getHistoryApps();
  if (result.status !== "ok") throw new Error(result.error);
  const ids = idsToTell(result.data);
  return result.data.map((known) => ({
    id: appId(known.app),
    label: known.name,
    hint: ids.get(appId(known.app)),
    count: known.count,
    choice: known,
  }));
};

/** The windows with their app and the transcribed files, which `file` says
 * they are; `within`: only the windows of these apps. */
export const loadWindowOptions = async (
  within: ChosenApp[],
  file: string,
): Promise<WindowOption[]> => {
  const result = await commands.getHistoryWindows(within);
  if (result.status !== "ok") throw new Error(result.error);
  return result.data.map((known) => ({
    id: windowId(known.window),
    label: windowName(known.window),
    hint: known.window.kind === "file" ? file : (known.app_name ?? undefined),
    icon: known.window.kind === "file" ? FILE_ICON : WINDOW_ICON,
    count: known.count,
    choice: known,
  }));
};
