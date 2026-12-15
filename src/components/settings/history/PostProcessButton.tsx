// DanyWhere: History's ✨ button. A click post-processes the current version,
// the one the entry shows, with the active prompts of the profile in use;
// the result goes on top as a new version and every version stays, so
// nothing asks first (user, 2026-11-19, H1 and H5). Its menu (H6, strand
// E2) lists every prompt of the shared library by name, in the order of the
// profile in use, the active ones checked; choosing one post-processes the
// version shown with that prompt alone, the result on top as well. For an
// entry with a spoken instruction (strand Z1), a click runs with it, as the
// dictation did, and the menu has an item that runs without it. Its first
// item opens a field for an instruction of one's own (user, 2026-11-29).
// With no prompt active such an instruction still runs alone (actions.rs),
// so then the wand opens that field, and its menu keeps the item, as long
// as post-processing is on with a provider and a model (ROADMAP section 3,
// item 6). Above the prompts, for an entry whose application is assigned to
// another profile than the one in use, an item post-processes it with that
// profile, as a dictation into the application would be today
// (`appProfile.ts`); greyed out with the reason where that profile can't.
import React, { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, WandSparkles } from "lucide-react";
import { cancelOnEscape } from "@/lib/escapeLayers";
import { ownRunIn } from "@/lib/bidi";
import type { AppProfileBlock } from "./appProfile";
import type { PostProcessAvailability } from "./postProcessEntry";
import { shortName, type PromptMenuItem } from "./promptMenu";

const KEYS = "settings.history.versions";

/** The reasons' keys under `settings.history.promptMenu`. */
const BLOCKED: Record<AppProfileBlock, string> = {
  off: "appProfileOff",
  no_provider: "appProfileNoProvider",
  no_model: "appProfileNoModel",
  no_prompt: "appProfileNoPrompt",
};

/** DanyWhere: the menu's item with the profile of the entry's
 * application. */
export interface AppProfileItem {
  /** The profile's name as shown. */
  profile: string;
  /** The application's name. */
  app: string;
  /** Why that profile can't post-process; `null`: it can. */
  blocked: AppProfileBlock | null;
  /** Post-processes the current version with that profile. */
  onRun: () => void;
}

interface PostProcessButtonProps {
  /** Whether post-processing can run with the current settings; when it
   * can't, the button says why. */
  availability: PostProcessAvailability;
  /** Post-processes the current version. */
  onRun: () => void;
  /** The library's prompts for the menu (`promptMenuItems`). */
  prompts: PromptMenuItem[];
  /** Post-processes the current version with prompt `promptId` alone. */
  onRunPrompt: (promptId: string) => void;
  /** Whether a prompt chosen by name can run: on and set up, active
   * prompts or not. */
  menuUsable: boolean;
  /** While the user edits the text: nothing may change the stack. */
  disabled?: boolean;
  /** DanyWhere: the entry has a spoken instruction, which a click and a
   * prompt chosen by name apply again; this post-processes the current
   * version without it. Undefined: no instruction, no such item. */
  onRunWithoutInstruction?: () => void;
  /** DanyWhere: opens the field for an instruction of one's own, which
   * runs with the active prompts. Undefined: no such item. */
  onRunWithInstruction?: () => void;
  /** DanyWhere: the item with the profile the entry's application has
   * today, where that is another one than the profile in use. Undefined:
   * no such item. */
  appProfile?: AppProfileItem;
}

export const PostProcessButton: React.FC<PostProcessButtonProps> = ({
  availability,
  onRun,
  prompts,
  onRunPrompt,
  menuUsable,
  disabled = false,
  onRunWithoutInstruction,
  onRunWithInstruction,
  appProfile,
}) => {
  const { t } = useTranslation();
  const ready = availability === "ready";
  // No prompt active, but an instruction of one's own can run: on, with a
  // provider and a model, as for a prompt chosen by name (`menuUsable`).
  const instructionOnly =
    availability === "not_set_up" &&
    menuUsable &&
    onRunWithInstruction !== undefined;
  const usable = (ready || instructionOnly) && !disabled;
  const withoutInstruction = ready ? onRunWithoutInstruction : undefined;
  const withInstruction =
    ready || instructionOnly ? onRunWithInstruction : undefined;
  // The items before the prompts: with an instruction of one's own, then
  // without the spoken one.
  const leading = [
    ...(withInstruction
      ? [{ key: "withInstruction", run: withInstruction }]
      : []),
    ...(withoutInstruction
      ? [{ key: "withoutSpokenInstruction", run: withoutInstruction }]
      : []),
  ];
  const menuEnabled =
    !disabled &&
    ((menuUsable && prompts.length > 0) ||
      leading.length > 0 ||
      appProfile !== undefined);
  const appProfileIndex = leading.length;
  const promptOffset = leading.length + (appProfile ? 1 : 0);
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const menuId = useId();

  // Close on a press outside or on Escape; the first item takes the focus.
  // Escape is heard on the window, so it closes the menu even when a click
  // left the focus outside it.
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

  useEffect(() => {
    if (!menuEnabled) setOpen(false);
  }, [menuEnabled]);

  const close = () => {
    setOpen(false);
    toggleRef.current?.focus({ preventScroll: true });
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

  // The tooltip may explain; the name a screen reader reads is one line.
  const label = ready
    ? t(`${KEYS}.postProcessFurther`)
    : instructionOnly
      ? t("settings.history.postProcessInstructionOnly")
      : availability === "off"
        ? t("settings.history.postProcessOff")
        : t("settings.history.postProcessNotSetUp");
  const title = ready
    ? `${label}\n${t(`${KEYS}.postProcessFurtherHint`)}`
    : instructionOnly
      ? `${label}\n${t("settings.history.postProcessInstructionOnlyHint")}`
      : label;
  const menuLabel = t("settings.history.promptMenu.button");

  // The item's line: the names cut to fit, each with its own direction in
  // a sentence written from right to left; its tooltip: the whole names,
  // then what it does or why it can't.
  const appProfileLine = (cut: (name: string) => string) => {
    if (!appProfile) return "";
    const sentence = t("settings.history.promptMenu.withAppProfile");
    return t("settings.history.promptMenu.withAppProfile", {
      profile: ownRunIn(sentence, cut(appProfile.profile)),
      app: ownRunIn(sentence, cut(appProfile.app)),
    });
  };
  const appProfileReason =
    appProfile?.blocked != null
      ? t(`settings.history.promptMenu.${BLOCKED[appProfile.blocked]}`)
      : null;
  const appProfileTitle = appProfile
    ? `${appProfileLine((name) => name)}\n${
        appProfileReason ??
        t("settings.history.promptMenu.withAppProfileHint", {
          app: appProfile.app,
        })
      }`
    : undefined;

  return (
    <div ref={wrapRef} className="relative flex items-center">
      <button
        type="button"
        onClick={usable ? (ready ? onRun : onRunWithInstruction) : undefined}
        aria-disabled={!usable || undefined}
        title={title}
        aria-label={label}
        className={`p-1.5 rounded-md flex items-center justify-center transition-colors ${
          usable
            ? "cursor-pointer text-ink-3 hover:text-logo-primary"
            : "cursor-not-allowed text-text/20"
        }`}
      >
        <WandSparkles width={16} height={16} />
      </button>
      <button
        ref={toggleRef}
        type="button"
        onClick={() =>
          menuEnabled ? (open ? close() : setOpen(true)) : undefined
        }
        onKeyDown={(event) => {
          if (menuEnabled && !open && event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
        aria-disabled={!menuEnabled || undefined}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        title={menuLabel}
        aria-label={menuLabel}
        className={`-ms-1 py-1.5 pe-1 rounded-md flex items-center justify-center transition-colors ${
          menuEnabled
            ? `cursor-pointer hover:text-logo-primary ${open ? "text-logo-primary" : "text-ink-3"}`
            : "cursor-not-allowed text-text/20"
        }`}
      >
        <ChevronDown width={12} height={12} aria-hidden="true" />
      </button>
      {open && (
        <div
          id={menuId}
          role="menu"
          aria-label={menuLabel}
          onKeyDown={onMenuKeyDown}
          className="absolute end-0 top-full mt-1 z-50 w-64 max-w-[80vw] bg-background border border-line rounded-lg shadow-lg p-1"
        >
          {leading.map((item, index) => (
            <button
              key={item.key}
              ref={(element) => {
                itemRefs.current[index] = element;
              }}
              type="button"
              role="menuitem"
              onClick={() => {
                close();
                item.run();
              }}
              className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-start text-sm text-text hover:bg-wash focus:bg-wash focus:outline-none cursor-pointer"
            >
              <span className="size-4 shrink-0" aria-hidden="true" />
              <span className="min-w-0 flex-1 truncate">
                {t(`settings.history.promptMenu.${item.key}`)}
              </span>
            </button>
          ))}
          {appProfile && (
            <button
              ref={(element) => {
                itemRefs.current[appProfileIndex] = element;
              }}
              type="button"
              role="menuitem"
              aria-disabled={appProfileReason !== null || undefined}
              title={appProfileTitle}
              onClick={() => {
                if (appProfileReason !== null) return;
                close();
                appProfile.onRun();
              }}
              className={`flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-start text-sm hover:bg-wash focus:bg-wash focus:outline-none ${
                appProfileReason === null
                  ? "text-text cursor-pointer"
                  : "text-text/40 cursor-not-allowed"
              }`}
            >
              <span className="size-4 shrink-0" aria-hidden="true" />
              <span className="min-w-0 flex-1">
                <span className="block truncate">
                  {appProfileLine(shortName)}
                </span>
                {appProfileReason !== null && (
                  <span className="block text-xs">{appProfileReason}</span>
                )}
              </span>
            </button>
          )}
          {(leading.length > 0 || appProfile) &&
            menuUsable &&
            prompts.length > 0 && (
              <div role="separator" className="my-1 border-t border-line" />
            )}
          {menuUsable && prompts.length > 0 && (
            <div className="px-2 py-1 text-xs text-ink-3">
              {t("settings.history.promptMenu.title")}
            </div>
          )}
          {(menuUsable ? prompts : []).map((prompt, index) => (
            <button
              key={prompt.id}
              ref={(item) => {
                itemRefs.current[index + promptOffset] = item;
              }}
              type="button"
              role="menuitemcheckbox"
              aria-checked={prompt.active}
              title={prompt.tooltip}
              onClick={() => {
                close();
                onRunPrompt(prompt.id);
              }}
              className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-start text-sm text-text hover:bg-wash focus:bg-wash focus:outline-none cursor-pointer"
            >
              <span className="flex size-4 shrink-0 items-center justify-center text-logo-primary">
                {prompt.active && (
                  <Check width={14} height={14} aria-hidden="true" />
                )}
              </span>
              <span className="min-w-0 flex-1 truncate">{prompt.label}</span>
              {prompt.active && (
                <span className="sr-only">
                  {t("settings.history.promptMenu.active")}
                </span>
              )}
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
