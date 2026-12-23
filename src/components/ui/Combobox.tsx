import React, {
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown } from "lucide-react";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { titleWhenCut } from "@/lib/cutText";
import { listFilter } from "@/lib/listFilter";
import { MENU_MARGIN } from "@/lib/menuPlacement";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";
import { FloatingMenus } from "./Dropdown";
import { Highlighted } from "./Highlighted";
import { SearchField } from "./SearchField";
import { useFloatingMenu } from "./useFloatingMenu";
import { useMenuLeft } from "./useMenuLeft";

/** An entry of a combobox's list. */
export interface ComboboxOption {
  /** What tells it from every other entry. */
  id: string;
  /** What is searched and shown, on one line. */
  label: string;
  /** What stands behind it, such as where it belongs. */
  hint?: string;
  icon?: React.ReactNode;
  /** How many there are of it. */
  count?: number;
}

/** The height of an entry, which the list counts by, and of the open list. */
const ROW = 32;
const LIST_HEIGHT = 8 * ROW;
/** The list's padding, above and below its entries. */
const PADDING = 4;
/** How many entries beyond the ones in sight are drawn. */
const BESIDE = 4;
/** How far PageUp and PageDown move. */
const PAGE = 7;

/** At least as wide as the field, else 24rem, never past the window. */
const MENU_WIDTH = "min-w-full w-[24rem] max-w-[calc(100vw-16px)]";

/** Where the list goes with the keys: nowhere, to its first or last entry. */
type Start = "none" | "first" | "last";

/** DanyWhere: a field with a list of values to choose from, for searching:
 * the editable combobox of the ARIA Authoring Practices, beside the
 * select-only one in `Dropdown.tsx`. A click into the field, ArrowDown or
 * typing opens the list, which `load` gives anew each time; what is typed
 * narrows it (`lib/listFilter.ts`).
 *
 * What is typed is a value of its own (`text`): no entry is active until an
 * arrow key or the mouse goes to one, and only then Enter takes it. Without
 * one Enter closes the list and leaves what is typed. ArrowUp on the first
 * entry goes back to the text. Escape closes the list, and only the next
 * one clears the field; Tab closes it and goes on.
 *
 * The field knows nothing of what its values are: it reports the entry
 * taken, with which its owner empties `text`, since what was typed only
 * narrowed the list, and the list stays open for the next one. `chosen`: the ids of the
 * values that are chosen, which the list marks; taking one of them again is
 * reported like any other. `single`: the field takes one value, so the list
 * closes once an entry is taken; what the owner does with the one before is
 * its own. `emptyText`: only what the list has can be taken, and what is
 * typed is worth nothing by itself: the list stays, saying so, where nothing
 * matches, it says `emptyText` where it has no entry at all, and Enter
 * takes the only match. `openAtOnce`: the field takes the focus and opens
 * its list as soon as it shows. `onRemoveLast`: Backspace in the empty
 * field. Within `FloatingMenus` the list lies over the window.
 * Only the entries in sight are drawn, so a list may have thousands. */
export const Combobox = <T extends ComboboxOption>({
  text,
  onText,
  load,
  chosen,
  single = false,
  emptyText,
  openAtOnce = false,
  onPick,
  onRemoveLast,
  sayCount,
  label,
  title,
  clearLabel,
  icon,
  invalid = false,
  className = "",
}: {
  text: string;
  onText: (text: string) => void;
  /** The list's entries, in their order; asked for each time it opens. */
  load: () => Promise<readonly T[]>;
  chosen: readonly string[];
  single?: boolean;
  emptyText?: string;
  openAtOnce?: boolean;
  onPick: (option: T) => void;
  onRemoveLast?: () => void;
  /** An entry's `count` in words, for a screen reader. */
  sayCount?: (count: number) => string;
  /** The field's name, which stands in it while it is empty. */
  label: string;
  title: string;
  clearLabel: string;
  icon: React.ReactNode;
  invalid?: boolean;
  className?: string;
}) => {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  // The list's entries, `null` until this opening's are there.
  const [options, setOptions] = useState<readonly T[] | null>(null);
  const [active, setActive] = useState(-1);
  // Whether the mouse went to the active entry, not a key.
  const [pointed, setPointed] = useState(false);
  const [scrolled, setScrolled] = useState(0);
  const [room, setRoom] = useState(LIST_HEIGHT);
  const id = useId();
  const listId = `${id}-list`;
  const emptyId = `${id}-empty`;
  const optionId = (index: number) => `${id}-option-${index}`;
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  /** Numbers the openings, so only the newest one's answer counts. */
  const opening = useRef(0);
  const start = useRef<Start>("none");
  /** Where the mouse was seen last: a browser tells of a mouse at rest too,
   * once the list opens, narrows or scrolls under it. */
  const mouse = useRef<string | null>(null);

  const filter = useMemo(
    () => listFilter(options ?? [], (option) => option.label),
    [options],
  );
  // Once the list is on the screen, so that opening it waits for nothing.
  useEffect(() => {
    if (options === null) return;
    const timer = setTimeout(filter.prepare);
    return () => clearTimeout(timer);
  }, [options, filter]);
  const shown = useMemo(() => filter.narrow(text), [filter, text]);
  // Where nothing matches what is typed there is nothing to choose, and it
  // is searched for all the same.
  // A field that takes only what the list has says it in the list.
  const mustChoose = emptyText !== undefined;
  const showsList =
    open &&
    options !== null &&
    (shown.length > 0 || text.trim() === "" || mustChoose);
  const floats = useContext(FloatingMenus);
  const menuLeft = useMenuLeft(showsList && !floats, box, menu);
  const floating = useFloatingMenu(
    showsList && floats,
    box,
    menu,
    LIST_HEIGHT,
    false,
    shown.length,
  );

  const height = floating ? Math.max(3 * ROW, floating.maxHeight) : room;

  const close = useCallback(() => {
    opening.current += 1;
    start.current = "none";
    setOpen(false);
    setOptions(null);
    setActive(-1);
  }, []);

  /** Brings an entry into sight. */
  const reveal = (index: number) => {
    const top = index * ROW;
    const above = menu.current?.scrollTop ?? 0;
    const inside = height - 2 * PADDING;
    const next = Math.max(Math.min(above, top), top + ROW - inside);
    if (menu.current) menu.current.scrollTop = next;
    setScrolled(next);
  };
  const goTo = (index: number) => {
    setActive(index);
    setPointed(false);
    if (index >= 0) reveal(index);
  };
  const toTop = () => {
    setActive(-1);
    if (menu.current) menu.current.scrollTop = 0;
    setScrolled(0);
  };

  const show = async (from: Start) => {
    start.current = from;
    if (open) return;
    opening.current += 1;
    const own = opening.current;
    mouse.current = null;
    setOpen(true);
    setScrolled(0);
    try {
      const found = await load();
      if (own === opening.current) setOptions(found);
    } catch (error) {
      // Not the same as a list without entries: none opens.
      console.error("Failed to load a list:", error);
      if (own === opening.current) close();
    }
  };

  useEffect(() => {
    if (!openAtOnce) return;
    input.current?.focus();
    void show("none");
    // As it shows, and never again.
  }, []);

  // The entry an arrow key opened the list for.
  useLayoutEffect(() => {
    if (!showsList || start.current === "none") return;
    const index = start.current === "first" ? 0 : shown.length - 1;
    start.current = "none";
    if (index >= 0 && index < shown.length) goTo(index);
  });

  // The list ends above the window's lower edge.
  useLayoutEffect(() => {
    if (!showsList || !box.current) return;
    const below =
      window.innerHeight -
      box.current.getBoundingClientRect().bottom -
      PADDING -
      MENU_MARGIN;
    setRoom(Math.max(3 * ROW, Math.min(LIST_HEIGHT, below)));
  }, [showsList]);
  // The entry the list opened on stays in sight in a list this short.
  useLayoutEffect(() => {
    if (active >= 0) reveal(active);
  }, [height]);

  // Escape closes the open list and nothing behind it, as a dropdown's.
  useEffect(() => {
    if (!showsList) return;
    return cancelOnEscape(window, close);
  }, [showsList, close]);

  const pick = (option: T) => {
    onPick(option);
    if (single) {
      close();
      return;
    }
    // Narrowed no more, the list begins anew.
    if (text !== "") toTop();
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (isComposingKeyEvent(event.nativeEvent)) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    const { key, altKey } = event;
    if (key === "Backspace" && !altKey) {
      if (text === "" && !event.repeat) onRemoveLast?.();
      return;
    }
    // Escape reaches here only without a list on the screen: the field it
    // clears doesn't open one.
    if (key === "Tab" || key === "Escape") {
      close();
      return;
    }
    const last = shown.length - 1;
    const keys: Record<string, (() => void) | undefined> = !showsList
      ? {
          ArrowDown: () => void show(altKey ? "none" : "first"),
          ArrowUp: () => void show("last"),
          Enter: open ? close : undefined,
        }
      : {
          ArrowDown: () => goTo(Math.min(active + 1, last)),
          ArrowUp: () => (altKey ? close() : goTo(Math.max(active - 1, -1))),
          PageDown: () => goTo(Math.min(active + PAGE, last)),
          PageUp: () => goTo(Math.max(active - PAGE, last < 0 ? -1 : 0)),
          Enter: () => {
            if (active >= 0) pick(shown[active]);
            else if (!mustChoose) close();
            else if (text.trim() !== "" && shown.length === 1) pick(shown[0]);
          },
        };
    const handle = keys[key];
    if (!handle) return;
    event.preventDefault();
    handle();
  };

  const numbers = useMemo(
    () => new Intl.NumberFormat(i18n.language),
    [i18n.language],
  );
  const first = Math.max(0, Math.floor(scrolled / ROW) - BESIDE);
  const end = Math.min(
    shown.length,
    Math.ceil((scrolled + height) / ROW) + BESIDE,
  );
  const drawn = Array.from(
    { length: Math.max(0, end - first) },
    (_, i) => first + i,
  );
  // The entry the keys are on is there for a screen reader, wherever the
  // wheel went meanwhile.
  if (active >= 0 && active < shown.length && !drawn.includes(active)) {
    drawn.push(active);
  }

  return (
    <SearchField
      boxRef={box}
      inputRef={input}
      value={text}
      onChange={(next) => {
        onText(next);
        start.current = "none";
        toTop();
        // Cleared by its button it opens nothing.
        if (document.activeElement === input.current && next !== "") {
          void show("none");
        }
      }}
      placeholder={label}
      title={title}
      clearLabel={clearLabel}
      icon={icon}
      invalid={invalid}
      className={className}
      list={
        <ChevronDown
          width={14}
          height={14}
          aria-hidden="true"
          className={`transition-transform duration-200 ${showsList ? "rotate-180" : ""}`}
        />
      }
      inputProps={{
        role: "combobox",
        "aria-autocomplete": "list",
        "aria-haspopup": "listbox",
        "aria-expanded": showsList,
        "aria-controls": showsList ? listId : undefined,
        "aria-activedescendant": !showsList
          ? undefined
          : shown.length === 0
            ? emptyId
            : active >= 0
              ? optionId(active)
              : undefined,
        onClick: () => void show("none"),
        onKeyDown,
        // A window that goes behind another keeps its field and its list.
        onBlur: (event) => {
          if (document.activeElement !== event.currentTarget) close();
        },
      }}
    >
      {showsList && (
        <div
          ref={menu}
          id={listId}
          role="listbox"
          aria-label={label}
          aria-multiselectable={!single}
          // A press in the list leaves the focus in the field.
          onMouseDown={(event) => event.preventDefault()}
          onScroll={(event) => setScrolled(event.currentTarget.scrollTop)}
          onMouseLeave={() => {
            if (pointed) setActive(-1);
          }}
          style={{
            ...(menuLeft === null ? {} : { left: menuLeft, right: "auto" }),
            ...floating,
            maxHeight: height,
            padding: PADDING,
          }}
          className={`absolute start-0 top-full mt-1 z-50 overflow-y-auto rounded-lg border border-line bg-background shadow-lg ${MENU_WIDTH}`}
        >
          {shown.length === 0 ? (
            <div
              id={emptyId}
              role="option"
              aria-selected={false}
              aria-disabled={true}
              className="px-2 py-1.5 text-sm text-ink-3"
            >
              {mustChoose && options?.length === 0
                ? emptyText
                : t("common.noOptionsFound")}
            </div>
          ) : (
            <div
              role="presentation"
              className="relative"
              style={{ height: shown.length * ROW }}
            >
              {drawn.map((index) => {
                const option = shown[index];
                const own = optionId(index);
                const isChosen = chosen.includes(option.id);
                return (
                  <div
                    key={option.id}
                    id={own}
                    role="option"
                    aria-selected={isChosen}
                    aria-posinset={index + 1}
                    aria-setsize={shown.length}
                    aria-labelledby={`${own}-label`}
                    aria-describedby={`${own}-hint ${own}-count`}
                    onClick={() => pick(option)}
                    onMouseEnter={(event) => titleWhenCut(event)}
                    onMouseMove={({ screenX, screenY }) => {
                      const at = `${screenX},${screenY}`;
                      const moved =
                        mouse.current !== null && mouse.current !== at;
                      mouse.current = at;
                      if (!moved || active === index) return;
                      setActive(index);
                      setPointed(true);
                    }}
                    style={{ top: index * ROW, height: ROW }}
                    className={`absolute inset-x-0 flex cursor-pointer items-center gap-2 rounded-md px-2 text-sm ${
                      isChosen ? "bg-logo-primary/15" : ""
                    } ${index === active ? (isChosen ? "ring-1 ring-inset ring-logo-primary" : "bg-wash") : ""}`}
                  >
                    {option.icon && (
                      <span aria-hidden="true" className="shrink-0 text-ink-3">
                        {option.icon}
                      </span>
                    )}
                    <span
                      id={`${own}-label`}
                      data-may-cut=""
                      dir="auto"
                      className={`min-w-0 flex-1 truncate text-left rtl:text-right ${isChosen ? "font-semibold" : ""}`}
                    >
                      <Highlighted
                        text={option.label}
                        ranges={filter.ranges(option.label, text)}
                      />
                    </span>
                    <span
                      id={`${own}-hint`}
                      data-may-cut=""
                      dir="auto"
                      onMouseEnter={(event) => titleWhenCut(event)}
                      className="max-w-[40%] shrink-0 truncate text-xs text-ink-3"
                    >
                      {option.hint}
                    </span>
                    <span
                      aria-hidden="true"
                      className="shrink-0 text-xs tabular-nums text-ink-3"
                    >
                      {option.count !== undefined &&
                        numbers.format(option.count)}
                    </span>
                    <span id={`${own}-count`} hidden>
                      {option.count !== undefined && sayCount?.(option.count)}
                    </span>
                    {isChosen && (
                      <Check
                        width={16}
                        height={16}
                        aria-hidden="true"
                        className="shrink-0 text-ink-2"
                      />
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}
    </SearchField>
  );
};
