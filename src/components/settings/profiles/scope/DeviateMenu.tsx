// DanyWhere: the layers button of a setting under the defaults (V3 of qa
// 2026-12-02_2350, replacing the line "All profiles follow [+ Profile]"):
// "Different value for a profile …" opens a menu of the profiles that
// follow the default here; choosing one gives it its own value, starting
// from the default, and its line appears under the setting. At a row's end
// it stays quiet until the row is hovered or holds the focus; a wrapper
// without a row of its own (the speech model's) shows it with its words.
// Within `FloatingMenus` (a dialog, which would cut it off at its edge) the
// menu lies over the window.
import React, { useContext, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Layers } from "lucide-react";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { FloatingMenus } from "@/components/ui/Dropdown";
import { Tooltip } from "@/components/ui/Tooltip";
import { useFloatingMenu } from "@/components/ui/useFloatingMenu";

export interface DeviateChoice {
  id: string;
  name: string;
}

interface DeviateMenuProps {
  /** The profiles that follow the default here, in their order. */
  profiles: readonly DeviateChoice[];
  onChoose: (profileId: string) => void;
  /** "icon": the quiet button at a row's end, shown while the row around
   * it (`group/scope`) is hovered or focused; "text": with its words. */
  look?: "icon" | "text";
  className?: string;
}

/** Shows while the setting's row is hovered or holds the focus, or while
 * its menu is open. */
const QUIET =
  "opacity-0 transition-opacity group-hover/scope:opacity-100 group-focus-within/scope:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100";

/** The most a menu over the window takes in height; the rest scrolls. */
const FLOAT_HEIGHT = 320;

export const DeviateMenu: React.FC<DeviateMenuProps> = ({
  profiles,
  onChoose,
  look = "icon",
  className = "",
}) => {
  const { t } = useTranslation();
  const label = t("settings.profileView.deviations.deviateFor");
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();
  const floats = useContext(FloatingMenus);
  const floating = useFloatingMenu(
    open && floats,
    toggleRef,
    menuRef,
    FLOAT_HEIGHT,
    false,
    profiles.length,
  );

  // The first profile takes the focus; a press outside or Escape closes
  // the menu. Escape is heard on the window (`cancelOnEscape`), since WebKit
  // gives a clicked button no keyboard focus.
  useEffect(() => {
    if (!open) return;
    itemRefs.current[0]?.focus({ preventScroll: true });
    const onDown = (event: MouseEvent) => {
      if (!wrapRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    const stopEscape = cancelOnEscape(window, () => {
      setOpen(false);
      toggleRef.current?.focus({ preventScroll: true });
    });
    return () => {
      document.removeEventListener("mousedown", onDown);
      stopEscape();
    };
  }, [open]);

  const choose = (profileId: string) => {
    setOpen(false);
    toggleRef.current?.focus({ preventScroll: true });
    onChoose(profileId);
  };

  const onMenuKeyDown = (event: React.KeyboardEvent) => {
    const items = itemRefs.current.filter(
      (item): item is HTMLButtonElement => item !== null,
    );
    const at = items.findIndex((item) => item === document.activeElement);
    const move = (to: number) => {
      event.preventDefault();
      items[(to + items.length) % items.length]?.focus();
    };
    if (event.key === "ArrowDown") move(at + 1);
    else if (event.key === "ArrowUp") move(at - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(items.length - 1);
    else if (event.key === "Tab") setOpen(false);
  };

  const trigger = (
    <button
      ref={toggleRef}
      type="button"
      aria-label={label}
      aria-haspopup="menu"
      aria-expanded={open}
      aria-controls={open ? menuId : undefined}
      onClick={() => setOpen((was) => !was)}
      onKeyDown={(event) => {
        if (!open && event.key === "ArrowDown") {
          event.preventDefault();
          setOpen(true);
        }
      }}
      className={
        look === "icon"
          ? `grid size-6 place-items-center rounded-md cursor-pointer text-ink-3 hover:bg-logo-primary/10 hover:text-logo-primary aria-expanded:bg-logo-primary/10 aria-expanded:text-logo-primary ${QUIET}`
          : "inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 text-xs cursor-pointer text-ink-3 hover:bg-logo-primary/10 hover:text-logo-primary aria-expanded:text-logo-primary"
      }
    >
      <Layers
        className={look === "icon" ? "size-4" : "size-3.5"}
        aria-hidden="true"
      />
      {look === "text" && <span>{label}</span>}
    </button>
  );

  return (
    <div ref={wrapRef} className={`relative flex ${className}`}>
      {look === "icon" ? <Tooltip text={label}>{trigger}</Tooltip> : trigger}
      {open && (
        <div
          ref={menuRef}
          id={menuId}
          role="menu"
          aria-label={label}
          onKeyDown={onMenuKeyDown}
          // Its own least width, not the small button's.
          style={floating ? { ...floating, minWidth: undefined } : undefined}
          className={`absolute top-full z-50 mt-1 w-max min-w-44 max-w-64 rounded-lg border border-line bg-background p-1 shadow-lg ${
            look === "icon" ? "end-0" : "start-0"
          } ${floating ? "overflow-y-auto" : ""}`}
        >
          <div
            aria-hidden="true"
            className="px-2 pt-1 pb-1.5 text-xs text-ink-3"
          >
            {label}
          </div>
          {profiles.map((profile, index) => (
            <button
              key={profile.id}
              ref={(item) => {
                itemRefs.current[index] = item;
              }}
              type="button"
              role="menuitem"
              onClick={() => choose(profile.id)}
              className="flex w-full items-center rounded-md px-2 py-1.5 text-start text-sm text-text hover:bg-wash focus:bg-wash focus:outline-none cursor-pointer"
            >
              <span className="min-w-0 flex-1 truncate">{profile.name}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
