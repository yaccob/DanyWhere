// DanyWhere: the tray's lines of the collected pieces open the page
// "Pieces" (Defaults › Post Process), and a piece's "Look at It …" opens it
// with that piece shown whole (`src-tauri/src/tray/collected_menu.rs`,
// `Place::Piece`). The defaults' group takes the piece once it shows it, a
// profile's leaves it to that one, and the group comes into view with its
// heading for a line without a piece too (`CollectedContextSettings.tsx`).
import { create } from "zustand";

interface PieceRequest {
  /** Whether the group is asked to come into view, until it did. */
  pending: boolean;
  /** The piece to show whole, until the group shows it. */
  piece: string | null;
  /** The page is asked for with the piece `id` open, or where `id` is empty
   * with the group alone (`navigationRequestStore`). */
  request: (id: string) => void;
  /** The group showed it. */
  taken: () => void;
}

export const useCollectedPieceRequest = create<PieceRequest>()((set) => ({
  pending: false,
  piece: null,
  request: (id) => set({ pending: true, piece: id === "" ? null : id }),
  taken: () => set({ pending: false, piece: null }),
}));
