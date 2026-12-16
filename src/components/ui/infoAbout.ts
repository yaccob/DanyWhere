import { createContext } from "react";

/** What an info button beside a title explains, by the ids of that title
 * (for the button's name: "More information" and the title) and of the
 * description under it. `SettingsGroup` gives it to its `titleAction`. */
export const InfoAbout = createContext<{
  titleId?: string;
  descriptionId?: string;
}>({});
