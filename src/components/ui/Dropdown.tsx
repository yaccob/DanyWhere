import React, {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { titleWhenCut } from "@/lib/cutText";
import { MENU_MARGIN, menuOffset } from "@/lib/menuPlacement";
import { useMenuLeft } from "./useMenuLeft";

export interface DropdownOption {
  value: string;
  label: React.ReactNode;
  description?: string;
  /** DanyWhere: more lines under the description, in its type, e.g. what
   * a local model is good for under its size and state, and what was
   * measured of it in the user's languages. */
  detail?: string | readonly string[];
  disabled?: boolean;
}

/** DanyWhere: an option's detail as lines, empty ones left out. */
const detailLines = (option: DropdownOption): readonly string[] =>
  (typeof option.detail === "string"
    ? [option.detail]
    : (option.detail ?? [])
  ).filter((line) => line.length > 0);

/** DanyWhere: the menu is at least as wide as its button and grows with
 * its longest entry up to 20rem, never past the window less its margins
 * (`MENU_MARGIN`, 8 px each side). A chosen entry's check and bold type
 * thus never break it into two lines (qa 2026-11-22_0233); longer entries
 * still wrap. Descriptions don't widen it: they wrap at the entries' width. */
const MENU_WIDTH = "min-w-full w-max max-w-[min(20rem,calc(100vw-16px))]";

/** DanyWhere: whether the menus of the dropdowns within lie over the window
 * instead of in the element around them: in a field that scrolls in itself
 * (the one at a box of the workflow's diagram) they would be cut off. */
export const FloatingMenus = React.createContext(false);

/** The gap between the button and a floating menu, and the height a menu
 * takes at most (`max-h-60`). */
const FLOAT_GAP = 4;
const FLOAT_HEIGHT = 240;

/** DanyWhere: what a screen reader names the field and its list by: the
 * text of the label already on the screen beside it (`ariaLabel`), or the
 * id of the element that shows it (`ariaLabelledBy`). One of them is
 * required, so a dropdown without a name doesn't compile. */
export type DropdownName =
  | { ariaLabel: string; ariaLabelledBy?: never }
  | { ariaLabelledBy: string; ariaLabel?: never };

/** DanyWhere: an option's label as plain text, for typing its first
 * letters; a label of elements gives the text inside them. */
const textOf = (node: React.ReactNode): string => {
  if (typeof node === "string" || typeof node === "number") return `${node}`;
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (React.isValidElement<{ children?: React.ReactNode }>(node)) {
    return textOf(node.props.children);
  }
  return "";
};

/** Letters typed within this time of each other search together. */
const TYPEAHEAD_MS = 500;
/** How far PageUp and PageDown move. */
const PAGE = 10;

interface DropdownBaseProps {
  options: DropdownOption[];
  className?: string;
  /** The menu's width, instead of `MENU_WIDTH`; where it opens is
   * measured either way. */
  menuClassName?: string;
  selectedValue: string | null;
  onSelect: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  onOpen?: () => void;
  /** Where the menu opens: below the button (default), or above it. */
  placement?: "below" | "above";
  /** Highlight colour for hover and selection. */
  tone?: "brand" | "neutral";
  /** DanyWhere: no minimum width, for a narrow column such as the sidebar. */
  compact?: boolean;
  /** DanyWhere: how many lines the chosen entry may take on the button, one
   * by default. What still doesn't fit ends in "…" and shows whole when one
   * points at it. */
  lines?: 1 | 2;
}

type DropdownProps = DropdownBaseProps & DropdownName;

/** DanyWhere: the select-only combobox of the ARIA Authoring Practices.
 * The field (`role="combobox"`) keeps the focus and opens a `listbox`;
 * the option the keys are on is its `aria-activedescendant`. Closed, the
 * arrows, Enter and Space open it (Home, End and a letter also move);
 * open, the arrows, Home, End, PageUp and PageDown move, letters typed in
 * a row find an option by its start, Enter, Space and Alt+ArrowUp choose,
 * Escape and Tab close without a choice. */
export const Dropdown: React.FC<DropdownProps> = ({
  options,
  selectedValue,
  onSelect,
  className = "",
  menuClassName,
  placeholder = "Select an option...",
  disabled = false,
  onOpen,
  placement = "below",
  tone = "brand",
  compact = false,
  lines = 1,
  ariaLabel,
  ariaLabelledBy,
}) => {
  const { t } = useTranslation();
  const floats = useContext(FloatingMenus);
  const [isOpen, setIsOpen] = useState(false);
  // DanyWhere: the option the keys are on, and whether a key moved it
  // there (only then is it marked, so the mouse sees what it saw before).
  const [active, setActive] = useState(-1);
  const [keyed, setKeyed] = useState(false);
  const typed = useRef({ text: "", at: 0 });
  const id = useId();
  const listId = `${id}-list`;
  const optionId = (index: number) => `${id}-option-${index}`;
  const emptyId = `${id}-empty`;
  const dropdownRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  // Where a floating menu lies in the window.
  const [floating, setFloating] = useState<React.CSSProperties | null>(null);

  useEffect(() => {
    const handleClickOutside = (event: MouseEvent) => {
      if (
        dropdownRef.current &&
        !dropdownRef.current.contains(event.target as Node)
      ) {
        setIsOpen(false);
      }
    };
    document.addEventListener("mousedown", handleClickOutside);
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, []);

  // DanyWhere: Escape closes the open list, heard on the window: WebKit
  // gives the clicked button no keyboard focus, so a key handler here never
  // heard it (qa 2026-11-22_0233). A dialog or menu behind stays open until
  // the next Escape. The focus goes back to the button.
  useEffect(() => {
    if (!isOpen || disabled) return;
    return cancelOnEscape(window, () => {
      setIsOpen(false);
      triggerRef.current?.focus();
    });
  }, [isOpen, disabled]);

  // DanyWhere: the open menu stays inside the window: flush with the
  // button's start edge, else with its end edge. Its width follows the
  // entries, so it is measured again when they or the choice change.
  const menuLeft = useMenuLeft(
    isOpen && !disabled,
    dropdownRef,
    menuRef,
    options,
    selectedValue,
  );

  // DanyWhere: a floating menu lies at its button wherever the window has
  // more room, below or above, and goes along as something scrolls.
  useLayoutEffect(() => {
    if (!isOpen || disabled || !floats) {
      setFloating(null);
      return;
    }
    const lay = () => {
      const button = triggerRef.current?.getBoundingClientRect();
      const menu = menuRef.current;
      if (!button || !menu) return;
      const viewport = document.documentElement;
      const below = viewport.clientHeight - button.bottom - FLOAT_GAP;
      const above = button.top - FLOAT_GAP;
      const wanted = Math.min(menu.scrollHeight + 2, FLOAT_HEIGHT);
      const up =
        placement === "above"
          ? above >= wanted || above > below
          : below < wanted && above > below;
      setFloating({
        position: "fixed",
        right: "auto",
        minWidth: button.width,
        left:
          button.left +
          menuOffset({
            anchorLeft: button.left,
            anchorRight: button.right,
            menuWidth: menu.getBoundingClientRect().width,
            viewportWidth: viewport.clientWidth,
            rtl: getComputedStyle(menu).direction === "rtl",
          }),
        maxHeight: Math.min(FLOAT_HEIGHT, up ? above : below) - MENU_MARGIN,
        margin: 0,
        ...(up
          ? {
              top: "auto",
              bottom: viewport.clientHeight - button.top + FLOAT_GAP,
            }
          : { top: button.bottom + FLOAT_GAP, bottom: "auto" }),
      });
    };
    lay();
    let asked = 0;
    const again = () => {
      cancelAnimationFrame(asked);
      asked = requestAnimationFrame(lay);
    };
    window.addEventListener("resize", again);
    window.addEventListener("scroll", again, true);
    return () => {
      cancelAnimationFrame(asked);
      window.removeEventListener("resize", again);
      window.removeEventListener("scroll", again, true);
    };
  }, [isOpen, disabled, floats, options, selectedValue, placement]);

  // DanyWhere: the option the keys are on stays in view. A floating menu
  // scrolls by itself, once it lies at its button: the browser would scroll
  // whatever holds the button too, away from under the pointer.
  const lies = floating !== null;
  useEffect(() => {
    if (!isOpen || active < 0) return;
    const option = document.getElementById(`${id}-option-${active}`);
    if (!floats) {
      option?.scrollIntoView?.({ block: "nearest" });
      return;
    }
    const menu = menuRef.current;
    if (!lies || !option || !menu) return;
    const seen = menu.getBoundingClientRect();
    const at = option.getBoundingClientRect();
    const top = seen.top + menu.clientTop;
    const bottom = top + menu.clientHeight;
    if (at.top < top) menu.scrollTop -= top - at.top;
    else if (at.bottom > bottom)
      menu.scrollTop += Math.min(at.bottom - bottom, at.top - top);
  }, [isOpen, active, id, floats, lies]);

  // The trigger's hover; in the menu, hover is grey so it never looks chosen.
  const hover =
    tone === "neutral" ? "hover:bg-wash" : "hover:bg-logo-primary/10";
  const chosen = tone === "neutral" ? "bg-line" : "bg-logo-primary/15";

  const selectedOption = options.find(
    (option) => option.value === selectedValue,
  );

  const enabled = (index: number) =>
    index >= 0 && index < options.length && !options[index].disabled;
  /** The option that can be chosen nearest `from` in `step`'s direction,
   * `from` itself included; none past the list's ends. */
  const nearest = (from: number, step: 1 | -1): number => {
    for (let i = from; i >= 0 && i < options.length; i += step) {
      if (enabled(i)) return i;
    }
    return -1;
  };
  const first = () => nearest(0, 1);
  const last = () => nearest(options.length - 1, -1);
  /** `steps` options on, over those that can't be chosen, stopping at the
   * last one that can. */
  const moved = (from: number, steps: number): number => {
    const step = steps > 0 ? 1 : -1;
    let at = from;
    for (let left = Math.abs(steps); left > 0; left--) {
      const next = nearest(at + step, step);
      if (next < 0) break;
      at = next;
    }
    return at < 0 ? (step > 0 ? first() : last()) : at;
  };
  /** Letters typed in a row: the next option after the active one whose
   * label starts with them; the same letter again goes on to the next. */
  const typeahead = (letter: string, from: number): number => {
    const now = Date.now();
    const before =
      now - typed.current.at < TYPEAHEAD_MS ? typed.current.text : "";
    const text = (before + letter).toLocaleLowerCase();
    typed.current = { text, at: now };
    const repeated = [...text].every((c) => c === text[0]);
    const search = repeated ? text[0] : text;
    const start = repeated || from < 0 ? from + 1 : from;
    for (let step = 0; step < options.length; step++) {
      const i =
        (((start + step) % options.length) + options.length) % options.length;
      if (
        enabled(i) &&
        textOf(options[i].label).trim().toLocaleLowerCase().startsWith(search)
      ) {
        return i;
      }
    }
    return from;
  };

  const selectedIndex = options.findIndex(
    (option) => option.value === selectedValue,
  );

  const open = (at: number, byKey: boolean) => {
    onOpen?.();
    setActive(at);
    setKeyed(byKey);
    setIsOpen(true);
    // A click doesn't give a button the focus in WebKit on macOS, and the
    // keys of the open list are the field's.
    triggerRef.current?.focus({ preventScroll: true });
  };

  const close = () => {
    setIsOpen(false);
    triggerRef.current?.focus({ preventScroll: true });
  };

  const handleSelect = (value: string) => {
    onSelect(value);
    close();
  };

  const handleToggle = () => {
    if (disabled) return;
    if (isOpen) setIsOpen(false);
    else open(enabled(selectedIndex) ? selectedIndex : first(), false);
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (disabled || event.metaKey || event.ctrlKey) return;
    const { key, altKey } = event;
    const letter = key.length === 1 && key !== " " && !altKey;
    if (!isOpen) {
      const from = enabled(selectedIndex) ? selectedIndex : first();
      const opening: Record<string, () => number> = {
        ArrowDown: () => from,
        ArrowUp: () => from,
        Enter: () => from,
        " ": () => from,
        Home: first,
        End: last,
      };
      typed.current = { text: "", at: 0 };
      const at = letter ? typeahead(key, from) : opening[key]?.();
      if (at === undefined) return;
      event.preventDefault();
      open(at, true);
      return;
    }
    const choose = () => {
      if (enabled(active)) handleSelect(options[active].value);
    };
    const moving: Record<string, () => void> = {
      ArrowDown: () => setActive(moved(active, 1)),
      ArrowUp: () => (altKey ? choose() : setActive(moved(active, -1))),
      Home: () => setActive(first()),
      End: () => setActive(last()),
      PageDown: () => setActive(moved(active, PAGE)),
      PageUp: () => setActive(moved(active, -PAGE)),
      Enter: choose,
      " ": choose,
    };
    if (key === "Tab") {
      setIsOpen(false);
      return;
    }
    const handle = letter
      ? () => setActive(typeahead(key, active))
      : moving[key];
    if (!handle) return;
    event.preventDefault();
    setKeyed(true);
    handle();
  };

  const nameProps = ariaLabelledBy
    ? { "aria-labelledby": ariaLabelledBy }
    : { "aria-label": ariaLabel };
  const showsList = isOpen && !disabled;
  const activeId = !showsList
    ? undefined
    : options.length === 0
      ? emptyId
      : active >= 0
        ? optionId(active)
        : undefined;

  return (
    <div className={`relative ${className}`} ref={dropdownRef}>
      <button
        type="button"
        ref={triggerRef}
        className={`px-2 py-[5px] text-sm font-semibold bg-wash border border-line-strong rounded-md ${compact ? "min-w-0" : "min-w-[200px]"} w-full text-start grid grid-cols-[minmax(0,1fr)_auto] ${lines === 1 ? "gap-2" : "gap-1"} items-center transition-all duration-150 ${
          disabled
            ? "opacity-50 cursor-not-allowed"
            : `${hover} cursor-pointer ${tone === "neutral" ? "hover:border-ink-3" : "hover:border-logo-primary"}`
        }`}
        onClick={handleToggle}
        // Not onMouseEnter: a disabled button gets no mouse events.
        onPointerEnter={(event) => titleWhenCut(event)}
        onKeyDown={onKeyDown}
        // Space's click comes with its release; the press already did it.
        onKeyUp={(event) => {
          if (event.key === " ") event.preventDefault();
        }}
        disabled={disabled}
        role="combobox"
        {...nameProps}
        aria-haspopup="listbox"
        aria-expanded={showsList}
        aria-controls={showsList ? listId : undefined}
        aria-activedescendant={activeId}
      >
        <span
          data-may-cut=""
          className={
            lines === 1
              ? "truncate"
              : "line-clamp-2 hyphens-auto break-words leading-tight"
          }
        >
          {selectedOption?.label || placeholder}
        </span>
        <svg
          aria-hidden="true"
          className={`w-4 h-4 transition-transform duration-200 ${isOpen ? "transform rotate-180" : ""}`}
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth={2}
            d="M19 9l-7 7-7-7"
          />
        </svg>
      </button>
      {showsList && (
        <div
          ref={menuRef}
          id={listId}
          role="listbox"
          {...nameProps}
          // A press in the list leaves the focus on the field.
          onMouseDown={(event) => event.preventDefault()}
          style={
            floating ??
            (menuLeft === null ? undefined : { left: menuLeft, right: "auto" })
          }
          className={`absolute start-0 ${placement === "above" ? "bottom-full mb-1" : "top-full mt-1"} bg-background border border-line rounded-lg shadow-lg z-50 max-h-60 overflow-y-auto p-1 ${
            menuClassName ?? MENU_WIDTH
          }`}
        >
          {options.length === 0 ? (
            <div
              id={emptyId}
              role="option"
              aria-selected={false}
              aria-disabled={true}
              className="px-2 py-1.5 text-sm text-ink-3"
            >
              {t("common.noOptionsFound")}
            </div>
          ) : (
            options.map((option, index) => {
              const isChosen = selectedValue === option.value;
              const lines = detailLines(option);
              const describedBy = [
                ...(option.description
                  ? [`${optionId(index)}-description`]
                  : []),
                ...lines.map((_, line) => `${optionId(index)}-detail-${line}`),
              ].join(" ");
              return (
                <button
                  key={option.value}
                  type="button"
                  id={optionId(index)}
                  role="option"
                  tabIndex={-1}
                  aria-selected={isChosen}
                  aria-disabled={option.disabled || undefined}
                  aria-posinset={index + 1}
                  aria-setsize={options.length}
                  aria-labelledby={`${optionId(index)}-label`}
                  aria-describedby={describedBy || undefined}
                  className={`flex w-full items-center gap-2 rounded-md px-2 text-sm text-start transition-colors duration-150 ${
                    option.description || detailLines(option).length > 0
                      ? "py-2"
                      : "py-1.5"
                  } ${isChosen ? chosen : `hover:bg-wash${keyed && index === active ? " bg-wash" : ""}`} ${
                    option.disabled ? "opacity-50 cursor-not-allowed" : ""
                  }`}
                  onClick={() => handleSelect(option.value)}
                  disabled={option.disabled}
                >
                  <span className="min-w-0 flex-1">
                    <span
                      id={`${optionId(index)}-label`}
                      className={`block whitespace-normal break-words ${
                        isChosen ? "font-semibold" : ""
                      }`}
                    >
                      {option.label}
                    </span>
                    {option.description && (
                      // w-0 min-w-full: wraps at the entries' width
                      // instead of widening the menu to its own.
                      <span
                        id={`${optionId(index)}-description`}
                        className="mt-0.5 block w-0 min-w-full whitespace-normal text-xs font-normal leading-snug text-ink-3"
                      >
                        {option.description}
                      </span>
                    )}
                    {lines.map((line, at) => (
                      <span
                        key={line}
                        id={`${optionId(index)}-detail-${at}`}
                        className="mt-0.5 block w-0 min-w-full whitespace-normal text-xs font-normal leading-snug text-ink-3"
                      >
                        {line}
                      </span>
                    ))}
                  </span>
                  {isChosen && (
                    <svg
                      width="16"
                      height="16"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth={2.2}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                      className="shrink-0 text-ink-2"
                    >
                      <path d="M5 12.5l4.5 4.5L19 7.5" />
                    </svg>
                  )}
                </button>
              );
            })
          )}
        </div>
      )}
    </div>
  );
};
