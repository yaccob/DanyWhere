import React, { useLayoutEffect, useRef, useState } from "react";
import type { TFunction } from "i18next";
import type { KeyHint } from "@/bindings";
import { keyHintPill } from "@/lib/overlayProfile";

const KEY_HINT_TEXTS: Record<KeyHint, string> = {
  too_short: "overlay.keyHint.tooShort",
  elevated: "overlay.keyHint.elevated",
  // The backend says them too, as the system's notification.
  keeps_running_in_tray: "tray.keepsRunningInTray",
  keeps_running: "tray.keepsRunning",
};

/** The sentence of `hint` (`danywhere_core::key_hints`) in `t`'s
 * language. */
export const keyHintText = (hint: KeyHint, t: TFunction): string =>
  t(KEY_HINT_TEXTS[hint]);

/**
 * DanyWhere: the compact pill with the dot and the sentence of a press
 * that came to nothing (`danywhere_core::key_hints`), of the window closed
 * while DanyWhere keeps running (`window_close`), or of a shortcut of the
 * collected context (`collectedNotice.ts`), like `LabelPill`, but on two
 * lines where one doesn't hold it (`keyHintPill`), in the window
 * `overlay.rs` makes taller for it (`OVERLAY_KEY_HINT_HEIGHT`).
 */
export const KeyHintPill: React.FC<{ label: string }> = ({ label }) => {
  const probeRef = useRef<HTMLSpanElement>(null);
  const [labelWidth, setLabelWidth] = useState<number>();
  useLayoutEffect(() => {
    const probe = probeRef.current;
    if (probe) setLabelWidth(Math.ceil(probe.getBoundingClientRect().width));
  }, [label]);
  const layout = labelWidth === undefined ? null : keyHintPill(labelWidth);
  return (
    <>
      <span ref={probeRef} className="sprobe skeyhint-probe" aria-hidden="true">
        {label}
      </span>
      <div
        className={`scard compact skeyhint ${layout?.lines === 2 ? "two-lines" : ""}`}
        style={layout ? { width: layout.width } : undefined}
        role="status"
      >
        <div className="sbase">
          <div className="sbase-l">
            <span className="sdot ready" />
          </div>
          <span className="swork-label skeyhint-label">{label}</span>
          <div className="sbase-r" />
        </div>
      </div>
    </>
  );
};
