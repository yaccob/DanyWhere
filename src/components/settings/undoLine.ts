/** One of the notices of `SettingsUndoNotices.tsx`. */
export interface UndoLine {
  key: string;
  text: string;
  /** When it ends, in the window's clock. */
  expiresAt: number;
  onUndo: () => void;
  onOver: () => void;
}
