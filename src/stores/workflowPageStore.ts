/**
 * DanyWhere: where the diagram of the page "Workflow" was, by the layer it
 * shows, while another page is open: a person who looked something up came back
 * to its top and no longer saw what they were building (2026-12-29). It lasts
 * as long as the window.
 */
import { create } from "zustand";

/** What one saw of the diagram. */
export interface SeenPlace {
  /** The point of it in the middle of its frame. */
  middle: { x: number; y: number };
  scale: number;
  /** It fitted the frame's width, and does so again. */
  fitted: boolean;
  /** The window's size (⌘+) it was seen at. */
  stage: number;
}

interface WorkflowPage {
  places: Record<string, SeenPlace>;
}

export const useWorkflowPage = create<WorkflowPage>(() => ({ places: {} }));

export const keepPlace = (of: string, place: SeenPlace): void =>
  useWorkflowPage.setState(({ places }) => ({
    places: { ...places, [of]: place },
  }));
