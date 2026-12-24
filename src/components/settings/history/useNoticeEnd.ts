// DanyWhere: ends a notice that offers "Undo" when its time is over.
import { useEffect } from "react";

export const useNoticeEnd = (expiresAt: number, onOver: () => void): void => {
  useEffect(() => {
    const timer = setTimeout(onOver, Math.max(0, expiresAt - Date.now()));
    return () => clearTimeout(timer);
  }, [expiresAt, onOver]);
};
