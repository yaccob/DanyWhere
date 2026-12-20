/**
 * workflow-colors.json in the app's data folder, beside the settings file,
 * as the app reads it: through the file plugin, whose scope lets the
 * settings window read this one file of the folder
 * (`src-tauri/capabilities/workflow-colours.json`,
 * `scripts/webview-access.test.ts`). A page that draws a workflow asks
 * `workflowColours()` before each picture, so a colour changed in the file
 * shows at the next one, without a new build or a restart.
 */
import { BaseDirectory, exists, readTextFile } from "@tauri-apps/plugin-fs";
import { COLOURS_FILE, readColours, type ColoursFile } from "./colours";

const IN_DATA_FOLDER = { baseDir: BaseDirectory.AppData };

export const appColoursFile: ColoursFile = {
  exists: () => exists(COLOURS_FILE, IN_DATA_FOLDER),
  read: () => readTextFile(COLOURS_FILE, IN_DATA_FOLDER),
};

/** The light and dark palettes as the file says them now, with what of
 * it didn't read. */
export const workflowColours = () => readColours(appColoursFile);
