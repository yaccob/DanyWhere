// DanyWhere: what is printed on this keyboard's keys, by the names the
// settings store them under, where that is something else than the name: on a
// German keyboard "y" is the key that says Z (`get_key_labels`,
// `danywhere_core::key_combo::key_labels`). `lib/followKeyLabels.ts` fills
// it, `lib/utils/keyboard.ts` reads it for every combination shown.
import { create } from "zustand";

interface KeyLabels {
  labels: Partial<Record<string, string>>;
}

export const useKeyLabelsStore = create<KeyLabels>()(() => ({ labels: {} }));
