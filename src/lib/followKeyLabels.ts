import i18n from "@/i18n";
import { commands, events } from "@/bindings";
import { KEY_LABELS_CHANGED } from "@/i18n/keyLabelsChange";
import { useKeyLabelsStore } from "@/stores/keyLabelsStore";

const same = (
  a: Partial<Record<string, string>>,
  b: Partial<Record<string, string>>,
): boolean =>
  Object.keys(a).length === Object.keys(b).length &&
  Object.entries(a).every(([name, label]) => b[name] === label);

/**
 * DanyWhere: keeps the labels of the keys (`stores/keyLabelsStore.ts`) what
 * the backend reads from the keyboard's layout, in every window: asked as the
 * window opens, after each change of the layout, and after each change of the
 * settings, since the library that registers the shortcuts decides which key
 * a stored name means. Where they changed, every text with a key is made
 * anew. Returns what ends it.
 */
export const followKeyLabels = (): (() => void) => {
  let last = 0;
  const ask = async () => {
    const mine = ++last;
    try {
      const labels = await commands.getKeyLabels();
      // A later question's answer counts, whichever comes first.
      if (mine !== last || !labels) return;
      if (same(labels, useKeyLabelsStore.getState().labels)) return;
      useKeyLabelsStore.setState({ labels });
      i18n.emit(KEY_LABELS_CHANGED);
    } catch (error) {
      console.warn("Failed to ask for the labels of the keys:", error);
    }
  };
  const listening = [
    events.keyLabelsChanged.listen(() => void ask()),
    events.settingsChanged.listen(() => void ask()),
  ];
  // Listening first, so that no change falls between.
  void Promise.allSettled(listening).then(ask);
  return () => {
    last = Infinity;
    for (const one of listening) {
      one
        .then((stop) => stop())
        .catch((error) =>
          console.warn("Failed to follow the labels of the keys:", error),
        );
    }
  };
};
