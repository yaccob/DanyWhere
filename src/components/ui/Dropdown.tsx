import React, { useContext, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { titleWhenCut } from "@/lib/cutText";
import { useFloatingMenu } from "./useFloatingMenu";
import { useMenuLeft } from "./useMenuLeft";

export interface DropdownOption {
  value: string;
  label: React.ReactNode;
  /** DanyWhere: the label in words, for typing its first letters, where it is
   * drawn, such as keys as caps. */
  text?: string;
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

/** The height a floating menu takes at most (`max-h-60`), and one whose
 * entries say more than their names, so that a few of them are whole. */
const FLOAT_HEIGHT = 240;
const FLOAT_HEIGHT_SAYING = 480;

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
  /** What stands in it while nothing is chosen; else that one is to choose. */
  placeholder?: string;
  disabled?: boolean;
  onOpen?: () => void;
  /** Where the menu opens: below the button (default), or above it. */
  placement?: "below" | "above";
  /** Highlight colour for hover and selection. */
  tone?: "brand" | "neutral";
  /** DanyWhere: no minimum width, for a narrow column such as the sidebar. */
  compact?: boolean;
  /** DanyWhere: how many entries at the top of the list stay in sight while the
   * others scroll under them, such as the two one mostly wants of a long list
   * that opens at the chosen one further down. */
  pinned?: number;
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
  placeholder,
  disabled = false,
  onOpen,
  placement = "below",
  tone = "brand",
  compact = false,
  lines = 1,
  pinned = 0,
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
  const pinnedRef = useRef<HTMLDivElement>(null);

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

  // DanyWhere: where a floating menu lies in the window.
  const floating = useFloatingMenu(
    isOpen && !disabled && floats,
    triggerRef,
    menuRef,
    options.some((one) => one.description || detailLines(one).length > 0)
      ? FLOAT_HEIGHT_SAYING
      : FLOAT_HEIGHT,
    placement === "above",
    options,
    selectedValue,
  );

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
    const above = pinnedRef.current;
    if (!lies || !option || !menu || above?.contains(option)) return;
    const seen = menu.getBoundingClientRect();
    const at = option.getBoundingClientRect();
    const edge = seen.top + menu.clientTop;
    const bottom = edge + menu.clientHeight;
    const top = edge + (above?.offsetHeight ?? 0);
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
        (options[i].text ?? textOf(options[i].label))
          .trim()
          .toLocaleLowerCase()
          .startsWith(search)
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

  const entry = (option: DropdownOption, index: number) => {
    const isChosen = selectedValue === option.value;
    const lines = detailLines(option);
    const describedBy = [
      ...(option.description ? [`${optionId(index)}-description`] : []),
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
              className="mt-0.5 block w-0 min-w-full whitespace-normal break-words text-xs font-normal leading-snug text-ink-3"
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
  };

  return (
    <div className={`relative ${className}`} ref={dropdownRef}>
      <button
        type="button"
        ref={triggerRef}
        className={`px-2 py-[5px] text-sm font-semibold bg-wash border border-line-strong rounded-md ${compact ? "min-w-0" : "min-w-[200px] narrow:min-w-0"} w-full text-start grid grid-cols-[minmax(0,1fr)_auto] ${lines === 1 ? "gap-2" : "gap-1"} items-center transition-all duration-150 ${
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
          {selectedOption?.label || (placeholder ?? t("common.choose"))}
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
            <>
              {pinned > 0 && (
                <div
                  ref={pinnedRef}
                  role="presentation"
                  data-pinned=""
                  className="sticky -top-1 z-10 -mx-1 -mt-1 mb-1 border-b border-line bg-background p-1"
                >
                  {options.slice(0, pinned).map(entry)}
                </div>
              )}
              {options
                .slice(pinned)
                .map((option, index) => entry(option, index + pinned))}
            </>
          )}
        </div>
      )}
    </div>
  );
};
