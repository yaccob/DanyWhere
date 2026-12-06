import React from "react";
import { LabelPill } from "./LabelPill";

/** The overlay states whose pill says where the dictation's text went. */
export type ReadyNoticeState = "clipboard" | "ready" | "not_ready";

type Translate = (key: string, options?: { keys: string }) => string;

interface ReadyNoticeProps {
  state: ReadyNoticeState;
  /** The platform's paste shortcut, ⌘V or Ctrl+V. */
  pasteKeys: string;
  /** The "Insert Last Dictation" service's shortcut, e.g. ⌃⇧V; null: none. */
  insertKeys: string | null;
  t: Translate;
}

/** Stands in for the keys while their sentence is translated: a character
 * of Unicode's private use area, which no translation holds. */
const KEYS_MARK = "\uE000";

/**
 * The translated sentence with the keys in it, kept left to right. In an
 * Arabic or Hebrew sentence the bidi algorithm gives ⌘, ⌃ and ⇧ (neutral
 * characters) the sentence's direction and draws ⌘V as "V⌘" and ⌃⇧V as
 * "V⇧⌃". Readers expect them left to right, as in English: Microsoft's
 * Arabic and Hebrew style guides and Apple's own system texts write them
 * so, and GTK and Chromium force it. `<bdi dir="ltr">` isolates them, in
 * every webview.
 */
const withKeys = (t: Translate, key: string, keys: string): React.ReactNode => {
  const text = t(key, { keys: KEYS_MARK });
  const at = text.indexOf(KEYS_MARK);
  if (at < 0) return text;
  return (
    <>
      {text.slice(0, at)}
      <bdi dir="ltr">{keys}</bdi>
      {text.slice(at + KEYS_MARK.length)}
    </>
  );
};

// Clipboard notice: the text was put on the clipboard instead of pasted.
// Ready notice: the text waits for the "Insert Last Dictation" service.
// Not ready: that service was called while a dictation was still running.
export const ReadyNotice: React.FC<ReadyNoticeProps> = ({
  state,
  pasteKeys,
  insertKeys,
  t,
}) => {
  const label =
    state === "clipboard"
      ? withKeys(t, "overlay.clipboard", pasteKeys)
      : state === "not_ready"
        ? t("overlay.notReady")
        : insertKeys
          ? withKeys(t, "overlay.ready", insertKeys)
          : t("overlay.readyNoShortcut");
  return <LabelPill label={label} />;
};
