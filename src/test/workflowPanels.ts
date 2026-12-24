// DanyWhere: the buttons above the diagram of the page "Workflow"
// (`components/settings/workflow/WorkflowBar.tsx`) and what they open.
import { act, fireEvent, screen, within } from "@testing-library/react";
import i18n from "@/i18n";
import type { Panel } from "@/components/settings/workflow/WorkflowBar";
import { press } from "./render";

/** The button that opens `panel`, whatever choice it names. */
export const panelButton = (panel: Panel): HTMLElement => {
  const named = i18n
    .t(`settings.workflow.bar.${panel}`, { mode: "\n" })
    .split("\n")[0];
  return screen
    .getAllByRole("button")
    .find(
      (button) =>
        button.closest("[data-workflow-bar]") !== null &&
        (button.textContent ?? "").startsWith(named),
    )!;
};

/** Opens `panel`, and gives what it holds. */
export const openPanel = async (panel: Panel) => {
  await press(panelButton(panel));
  return inPanel();
};

export const inPanel = () => within(screen.getByRole("dialog", MODAL));
/** Whether one is open. */
export const panelOpen = (): boolean =>
  document.querySelector('[role="dialog"][aria-modal="true"]') !== null;

const MODAL = {
  name: (_: string, element: Element) =>
    element.getAttribute("aria-modal") === "true",
};

/** Escape, which the window hears wherever the keys are. */
export const pressEscape = async () => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
  });
  await act(async () => {});
};
