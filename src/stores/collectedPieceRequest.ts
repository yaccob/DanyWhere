// DanyWhere: the tray's lines of the collected pieces open the page
// "Pieces" (Defaults › Post Process), and a piece's "Look at It …" opens it
// with that piece shown whole (`src-tauri/src/tray/collected_menu.rs`,
// the event `showCollectedPiece`). The group takes the piece once it shows
// it (`CollectedContextSettings.tsx`).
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
  /** The piece to show whole, until the group shows it. */
  piece: string | null;
  /** Shows the page, with the piece `id` open where it isn't empty. */
  request: (id: string) => void;
  /** The group showed it. */
  taken: () => void;
}

export const useCollectedPieceRequest = create<PieceRequest>()((set) => ({
  piece: null,
  request: (id) => {
    set({ piece: id === "" ? null : id });
    openLocation(PIECES_PAGE);
  },
  taken: () => set({ piece: null }),
}));

/** Listens for the tray's asks; what it returns ends the listening. */
export const listenForPieceRequests = (): Promise<() => void> =>
  events.showCollectedPiece.listen(({ payload }) =>
    useCollectedPieceRequest.getState().request(payload.id),
  );
