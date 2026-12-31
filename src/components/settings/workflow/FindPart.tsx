import React, {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { Search } from "lucide-react";
import type { WorkflowView } from "@/bindings";
import { KeyedText } from "@/components/shared/KeyedText";
import { Keycaps } from "@/components/shared/Keycaps";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { usePressAway } from "@/hooks/usePressAway";
import { samePress } from "@/lib/keyPress";
import {
  formatKeyCombination,
  isComposingKeyEvent,
  type OSType,
} from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { openLocation } from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { SearchField } from "../../ui/SearchField";
import {
  chosenThere,
  followPicture,
  isSame,
  type Chosen,
} from "./followPicture";
import {
  appKeysOn,
  findEntries,
  narrowed,
  withKeys,
  type FindEntry,
} from "./findEntries";

/** How far PageUp and PageDown move in the list. */
const PAGE = 7;

/**
 * DanyWhere: "Find" on the page "Workflow": a field over the list of all
 * circles and boxes, which what is typed makes shorter (`findEntries.ts`),
 * and "Press a Key", after which the next keys pressed leave the boxes they
 * move, or name the shortcut of the whole app they are. One box alone is
 * gone to at once. The keys stay in the field, where the arrows go through
 * the list and Enter takes an entry, as in a combobox whose list is always
 * open.
 *
 * The press is recorded as "Change Key" records one, with every shortcut
 * off meanwhile, so a start key starts no dictation; Escape, a click beside
 * it, another window in front and closing this one end it
 * (`useShortcutCapture`, `lookUp`).
 */
export const FindPart: React.FC<{
  drawn: Drawn;
  view: WorkflowView;
  /** The prompts a step takes that names none. */
  prompts: string;
  os: OSType;
  fieldRef: React.RefObject<HTMLInputElement>;
  onChoose: (at: Chosen) => void;
}> = ({ drawn, view, prompts, os, fieldRef, onChoose }) => {
  const { t } = useTranslation();
  const [typed, setTyped] = useState("");
  /** The keys pressed, which the list is of. */
  const [pressed, setPressed] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const bindings = useSettingsStore((state) => state.settings?.bindings);

  const all = useMemo(
    () => findEntries(drawn, view, prompts, os, t),
    [drawn, view, prompts, os, t],
  );
  const ofKeys = useMemo(
    () => (pressed === null ? all : withKeys(all, pressed)),
    [all, pressed],
  );
  const shown = useMemo(() => narrowed(ofKeys, typed, t), [ofKeys, typed, t]);
  const on = Math.min(active, shown.length - 1);
  // The workflow changed while the list is open: the entry marked is still
  // the one Enter takes, whatever number and place it has now.
  const marked = useRef<{ drawn: Drawn; at: Chosen | null } | null>(null);
  useLayoutEffect(() => {
    const was = marked.current;
    marked.current = { drawn, at: shown[on]?.at ?? null };
    if (!was?.at || was.drawn === drawn) return;
    const there = chosenThere(was.at, followPicture(was.drawn, drawn));
    const index = shown.findIndex(({ at }) => isSame(at, there));
    if (there && index >= 0) setActive(index);
  }, [drawn, shown, on]);
  const optionId = (index: number) => `${id}-${index}`;

  const choose = (entry: FindEntry | undefined) => {
    if (entry) onChoose(entry.at);
  };

  const latest = useRef({ all, bindings, onChoose });
  latest.current = { all, bindings, onChoose };
  const onCapture = useCallback((keys: string) => {
    const { all, bindings, onChoose } = latest.current;
    const found = withKeys(all, keys);
    if (found.length === 1 && !appKeysOn(keys, bindings).length) {
      onChoose(found[0].at);
      return;
    }
    setTyped("");
    setActive(0);
    setPressed(keys);
  }, []);
  const { capturing, partial, start, cancel } = useShortcutCapture(
    "workflow_find",
    os,
    { onCapture, escapeCancels: true, lookUp: true },
  );
  const asks = useRef<HTMLDivElement>(null);
  usePressAway(capturing, asks, cancel);
  // The keys are the window's while it records, off the button that a space
  // bar would press; then they are the field's again.
  const recorded = useRef(false);
  useLayoutEffect(() => {
    if (capturing) asks.current?.focus();
    else if (recorded.current) fieldRef.current?.focus();
    recorded.current = capturing;
  }, [capturing, fieldRef]);

  useEffect(() => {
    list.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [on, shown]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (isComposingKeyEvent(event.nativeEvent)) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
      return;
    const last = shown.length - 1;
    const to: Record<string, number> = {
      ArrowDown: on + 1,
      ArrowUp: on - 1,
      PageDown: on + PAGE,
      PageUp: on - PAGE,
    };
    if (event.key in to) setActive(Math.max(0, Math.min(to[event.key], last)));
    // The Enter that opened this, still held down, takes nothing.
    else if (event.key === "Enter") {
      if (!event.repeat) choose(shown[on]);
    } else return;
    event.preventDefault();
  };

  const keys = pressed === null ? "" : formatKeyCombination(pressed, os, t);
  const ofApp = pressed === null ? [] : appKeysOn(pressed, bindings);
  const cancels =
    pressed !== null &&
    !!view.cancel_keys &&
    samePress(view.cancel_keys, pressed);
  return (
    <div className="flex h-full min-h-0 flex-col gap-2 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          inputRef={fieldRef}
          value={typed}
          onChange={(next) => {
            setTyped(next);
            setActive(0);
          }}
          placeholder={t("settings.workflow.find.search")}
          title={t("settings.workflow.find.search")}
          clearLabel={t("common.clear")}
          icon={<Search width={14} height={14} aria-hidden="true" />}
          className="max-w-full flex-1"
          inputProps={{
            role: "combobox",
            "aria-autocomplete": "list",
            "aria-haspopup": "listbox",
            "aria-expanded": shown.length > 0,
            "aria-controls": `${id}-list`,
            "aria-activedescendant": shown.length ? optionId(on) : undefined,
            onKeyDown,
          }}
        />
        {capturing ? (
          <div
            ref={asks}
            tabIndex={-1}
            role="status"
            data-testid="workflow-find-keys"
            className="rounded-md border border-logo-primary bg-logo-primary/20 px-2 py-1 font-semibold focus:outline-none"
          >
            {partial ? (
              <Keycaps binding={partial} osType={os} size="line" partial />
            ) : (
              t("settings.workflow.edit.pressKeys")
            )}{" "}
            <span className="font-normal text-ink-2">
              {t("settings.workflow.drawing.corner", {
                key: formatKeyCombination("esc", os, t),
              })}
            </span>
          </div>
        ) : (
          <Button variant="secondary" size="sm" onClick={() => void start()}>
            {t("settings.workflow.find.press")}
          </Button>
        )}
      </div>
      {pressed !== null && (
        <div
          role="status"
          data-testid="workflow-find-pressed"
          className="space-y-1"
        >
          {ofApp.map((app) => (
            <p key={app}>
              {t("settings.workflow.find.appKey", {
                keys,
                name: t(`settings.general.shortcut.bindings.${app}.name`),
              })}{" "}
              <button
                type="button"
                className="cursor-pointer text-logo-primary underline"
                onClick={() =>
                  openLocation({ kind: "application", page: "general" })
                }
              >
                {t("sidebar.areas.application")} › {t("sidebar.general")}
              </button>
            </p>
          ))}
          {cancels && <p>{t("settings.workflow.find.cancelKey", { keys })}</p>}
          <p className="flex flex-wrap items-center gap-2">
            {(ofKeys.length > 0 || (!ofApp.length && !cancels)) && (
              <span>
                {t(
                  `settings.workflow.find.${ofKeys.length ? "boxesOf" : "noBox"}`,
                  { keys },
                )}
              </span>
            )}
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setPressed(null);
                setActive(0);
                fieldRef.current?.focus();
              }}
            >
              {t("settings.workflow.find.all")}
            </Button>
          </p>
        </div>
      )}
      {shown.length === 0 && ofKeys.length > 0 && (
        <p role="status" className="text-ink-2">
          {t("common.noOptionsFound")}
        </p>
      )}
      <ul
        ref={list}
        id={`${id}-list`}
        role="listbox"
        // A list that scrolls would else be a stop of the Tab key.
        tabIndex={-1}
        aria-label={t("settings.workflow.bar.find")}
        data-testid="workflow-find-list"
        className="min-h-24 flex-1 overflow-y-auto focus:outline-none"
        // A press in the list leaves the keys in the field.
        onMouseDown={(event) => event.preventDefault()}
      >
        {shown.map((entry, index) => (
          <li
            key={entry.id}
            id={optionId(index)}
            role="option"
            aria-selected={index === on}
            data-finds={entry.id}
            className={`cursor-pointer rounded-md px-2 py-1 break-words ${index === on ? "bg-logo-primary/15 ring-1 ring-inset ring-logo-primary" : "hover:bg-wash"} ${entry.at.kind === "box" ? "ms-4" : ""}`}
            onClick={() => choose(entry)}
          >
            <span className="flex flex-wrap justify-between gap-x-3">
              <span className="min-w-0 font-semibold">
                <KeyedText text={entry.shown?.title ?? entry.title} />
              </span>
              {entry.place && (
                <span className="text-xs text-ink-3">{entry.place}</span>
              )}
            </span>
            {entry.shown && (
              <span className="block text-ink-2">
                <KeyedText text={entry.shown.does} />
              </span>
            )}
            {entry.prompt && (
              <span className="block text-xs text-ink-3">{entry.prompt}</span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
};
