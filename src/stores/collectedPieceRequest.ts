// DanyWhere: the tray's lines of the collected pieces open the page
// "Pieces" (Defaults › Post Process), and a piece's "Look at It …" opens it
// with that piece shown whole (`src-tauri/src/tray/collected_menu.rs`,
// the event `showCollectedPiece`). The defaults' group takes the piece once
// it shows it, a profile's leaves it to that one, and the group comes into
// view with its heading for a line without a piece too
// (`CollectedContextSettings.tsx`).
import { create } from "zustand";
import { events } from "@/bindings";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "./navigationRequestStore";

/** Where the group "Pieces" is. */
export const PIECES_PAGE: NavLocation = {
  kind: "defaults",
  page: "postprocessing",
};

interface PieceRequest {
  /** Whether the group is asked to come into view, until it did. */
  pending: boolean;
  /** The piece to show whole, until the group shows it. */
  piece: string | null;
  /** Shows the page, with the piece `id` open where it isn't empty; nothing
   * while a dialog is open that keeps its page (`openLocation`, which
   * `windowWasShown` goes to). */
  request: (id: string, windowWasShown?: boolean) => void;
  /** The group showed it. */
  taken: () => void;
}

export const useCollectedPieceRequest = create<PieceRequest>()((set) => ({
  pending: false,
  piece: null,
  request: (id, windowWasShown) => {
    if (!openLocation(PIECES_PAGE, windowWasShown)) return;
    set({ pending: true, piece: id === "" ? null : id });
  },
  taken: () => set({ pending: false, piece: null }),
}));

/** Listens for the tray's asks; what it returns ends the listening. */
export const listenForPieceRequests = (): Promise<() => void> =>
  events.showCollectedPiece.listen(({ payload }) =>
    useCollectedPieceRequest
      .getState()
      .request(payload.id, payload.window_was_shown),
  );
