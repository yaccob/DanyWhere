import React, { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "../../ui/Button";
import { useOsType } from "@/hooks/useOsType";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { usePressAway } from "@/hooks/usePressAway";
import { KeyChoiceRefusal } from "@/components/shared/KeyChoiceRefusal";
import { Keycaps } from "@/components/shared/Keycaps";

interface AddKeyButtonProps {
  /** The capture's id for a capture that starts at `now`, e.g.
   * `end_key:end_<now>`. */
  captureId: (now: number) => string;
  /** The button's text ("Add End Shortcut"), or the key it changes. */
  label: React.ReactNode;
  /** DanyWhere: what a screen reader and the pointer call the button where
   * its text is the key itself ("Change Key: ⌃ Space"). */
  name?: string;
  /** What the capture asks for before a key is down. */
  pressKeys: string;
  /** Adds the entry with the recorded combination; `now` is when the
   * capture started, for the new entry's id. */
  onAdd: (shortcut: string, now: number) => Promise<void> | void;
  disabled?: boolean;
  /** DanyWhere: told when the capture starts and ends, e.g. so that an open
   * row leaves Escape to the capture. */
  onCapturingChange?: (capturing: boolean) => void;
  /** DanyWhere: the keys become no shortcut, so any will do
   * (`useShortcutCapture`). */
  lookUp?: boolean;
}

/**
 * DanyWhere: "Add End Shortcut", "Add Hold Shortcut", "Add Start
 * Shortcut" (qa 2026-11-22_2134, 2026-11-26_1810): records a combination
 * first and adds the entry only with it; Escape or a press elsewhere adds
 * nothing.
 */
export const AddKeyButton: React.FC<AddKeyButtonProps> = ({
  captureId,
  label,
  name,
  pressKeys,
  onAdd,
  disabled = false,
  onCapturingChange,
  lookUp,
}) => {
  const osType = useOsType();
  // `now` is kept so the capture's id stays the same while it runs.
  const [now, setNow] = useState(() => Date.now());
  // The capture must keep one callback while it runs: a new one would
  // restart it and lose the keys pressed so far.
  const latest = useRef({ onAdd, now });
  latest.current = { onAdd, now };
  const onCapture = useCallback(async (shortcut: string) => {
    const { onAdd: add, now: at } = latest.current;
    await add(shortcut, at);
    setNow(Date.now());
  }, []);
  const { capturing, partial, refusal, start, cancel } = useShortcutCapture(
    captureId(now),
    osType,
    { onCapture, escapeCancels: true, lookUp },
  );
  const ref = useRef<HTMLDivElement | null>(null);
  usePressAway(capturing, ref, cancel);
  const reported = useRef(onCapturingChange);
  reported.current = onCapturingChange;
  useEffect(() => {
    reported.current?.(capturing);
    if (!capturing) return;
    // Ended by going away, too.
    return () => reported.current?.(false);
  }, [capturing]);

  if (capturing) {
    return (
      <div
        ref={ref}
        className="inline-block px-2 py-1 text-sm font-semibold border border-logo-primary bg-logo-primary/20 rounded-md"
      >
        {partial ? (
          <Keycaps binding={partial} osType={osType} size="line" partial />
        ) : (
          pressKeys
        )}
        <KeyChoiceRefusal refusal={partial ? null : refusal} className="mt-1" />
      </div>
    );
  }
  return (
    <Button
      variant="secondary"
      size="sm"
      disabled={disabled}
      aria-label={name}
      title={name}
      onClick={() => void start()}
    >
      {label}
    </Button>
  );
};
