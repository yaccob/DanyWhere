import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import {
  keycapLabel,
  type OSType,
  spaceDoesNotClick,
} from "@/lib/utils/keyboard";
import { prefersReducedMotion } from "@/lib/utils/motion";
import { Clock } from "lucide-react";
import { Button } from "../../ui/Button";
import { TextLink } from "../../ui/TextLink";
import { CapturedKeys, captureHintKey, Keycaps } from "../../shared/Keycaps";
import { Mascot } from "../../shared/Mascot";
import TrayIcon from "../../icons/TrayIcon";
import { DesktopBar } from "../DesktopBar";
import { WindowBar } from "../WindowBar";
import { OnboardingShell, ScreenSub, ScreenTitle } from "../OnboardingShell";
import { LinuxGuide } from "../LinuxGuide";
import { TrayPanel } from "../TrayPanel";
import { useOnboardingStore } from "../onboardingStore";
import { useTryEngine } from "../useTryEngine";
import { MicrophoneDropdown } from "../../settings/MicrophoneSelector";
import { useSettings } from "@/hooks/useSettings";
import { DONE_HOW_KEY, doneHow } from "../doneText";
import type { CatalogModel } from "@/lib/models/catalog";
import {
  afterTake,
  nameFixed,
  nameRight,
  namesDue,
  namesOver,
  termsLineKey,
  withTerms,
} from "../firstTerms";
import {
  setSetupTerms,
  useAccountName,
  useTermsNotFound,
  useTermsWay,
} from "../useFirstTerms";
import { NameTools } from "./NameExercise";
import { useKeyTest } from "../useKeyTest";
import { HeardLine, useKeyProblem } from "./KeyTest";
import "./tryit.css";

type Mood = "point" | "listen" | "cheer" | "oops" | "ready" | "windup";

/**
 * Moving into All set: wind up (auto only), high five (not Skip), fly to the
 * tray icon, open its panel.
 */
type Stage = "try" | "windup" | "five" | "fly" | "set";
/** What started it: the last take, the High five button (or Finish), Skip. */
type How = "auto" | "five" | "skip";

/** "Give me five" is up this long, the glove winding up, before it's given. */
const WINDUP_MS = 950;
/** The flight from the note's corner into the icon. */
const FLIGHT_MS = 560;
/** How far through the flight the glove starts fading into the icon. */
const FADE_FROM = 0.7;

/** The bubble's content. A new `id` fades in; the same `id` stays mounted.
 * DanyWhere: `tools`, the names exercise's controls, stand under the line
 * outside the bubble's live region. */
type Say = (
  | {
      shape: "instruction";
      id: string;
      line: React.ReactNode;
      mood: Mood;
      tools?: React.ReactNode;
      /** DanyWhere: the key test's problem beside the instruction, tinted
       * as a problem (`KeyTest.tsx`). */
      tint?: "problem";
    }
  | {
      shape: "outcome" | "problem";
      id: string;
      line: string;
      sub: React.ReactNode;
      mood: Mood;
      tools?: React.ReactNode;
    }
) & {
  /** DanyWhere: what the key test says under the line: the time the keys
   * were held, or why they didn't arrive. */
  note?: React.ReactNode;
};

/**
 * Animates to its content's size. Wrapped text is narrowed as far as it goes
 * without adding a line; DanyWhere: not with `wide`, whose fields would
 * shrink without ever adding one (the names exercise).
 */
const EasedSize: React.FC<{ children: React.ReactNode; wide?: boolean }> = ({
  children,
  wide = false,
}) => {
  const inner = useRef<HTMLDivElement>(null);
  const keepWide = useRef(wide);
  keepWide.current = wide;
  const [size, setSize] = useState<{ width: number; height: number }>();
  useLayoutEffect(() => {
    const el = inner.current;
    if (!el) return;
    const measure = () => {
      el.style.width = "";
      const height = el.offsetHeight;
      // offsetWidth rounds down, so +1 guarantees no wrap. Layout sizes, not
      // getBoundingClientRect, so the transition's scale can't skew them.
      let fits = el.offsetWidth + 1;
      let wraps = keepWide.current ? fits - 1 : 0;
      while (fits - wraps > 1) {
        const mid = Math.floor((fits + wraps) / 2);
        el.style.width = `${mid}px`;
        if (el.offsetHeight > height) wraps = mid;
        else fits = mid;
      }
      el.style.width = `${fits}px`;
      setSize((was) =>
        was?.width === fits && was.height === height
          ? was
          : { width: fits, height },
      );
    };
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    // The pinned width hides content shrinking: remeasure on DOM changes too.
    const mo = new MutationObserver(measure);
    mo.observe(el, { childList: true, subtree: true, characterData: true });
    measure();
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  }, []);
  return (
    <div className="try-eased" style={size}>
      <div ref={inner} className="try-eased-inner">
        {children}
      </div>
    </div>
  );
};

/** The shortcut's keys in a bubble line; when idle, click to record new ones. */
const LineKeys: React.FC<{
  binding: string;
  os: OSType;
  pressed: boolean;
  /** Start changing them; absent while a take's going on. */
  onChange?: () => void;
  /** Tip anchor; drawn by the bubble so its edge can't clip it. */
  onTip?: (el: HTMLElement | null) => void;
  label?: string;
}> = ({ binding, os, pressed, onChange, onTip, label }) => {
  const keys = (
    <Keycaps
      className={onChange ? "" : "try-keys"}
      binding={binding}
      osType={os}
      size="line"
      pressed={pressed}
      lift={!!onChange}
    />
  );
  if (!onChange) return keys;
  const show = (ev: React.SyntheticEvent<HTMLElement>) =>
    onTip?.(ev.currentTarget);
  const hide = () => onTip?.(null);
  return (
    <button
      type="button"
      className="try-keys try-keys-change group/keycaps"
      aria-label={label}
      // The cursor stays in the note, so the next take still lands there.
      onMouseDown={(ev) => ev.preventDefault()}
      {...spaceDoesNotClick}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={(ev) => ev.currentTarget.matches(":focus-visible") && show(ev)}
      onBlur={hide}
      onClick={() => {
        hide();
        onChange();
      }}
    >
      {keys}
    </button>
  );
};

interface TryItProps {
  progress: { index: number; count: number };
  os: OSType;
  /** Open directly on All set. */
  finished: boolean;
  model: CatalogModel | undefined;
  /** The model is on disk. */
  ready: boolean;
  /** Download status, shown in All set's panel while in progress. */
  download: React.ReactNode;
  /** A take was too slow: go pick a faster model. */
  onChangeModel: () => void;
  /** Edit from All set's panel, then return here. */
  onEdit: (to: "welcome" | "model") => void;
  /** DanyWhere: All set's line with the names and terms: finish and open
   * the page with the word list. */
  onOpenTerms?: () => void;
  onBack: () => void;
  onArrive: () => void;
  onUnfinish: () => void;
  onDone: () => void;
  /** DanyWhere: a screen comes between Try it and All set (setting up
   * post-processing). Called once the glove has landed in the tray,
   * instead of opening All set here and calling `onArrive`. */
  onLanded?: () => void;
  /** DanyWhere: on the server's way, while the server doesn't let him in
   * yet (sidecar qa 2026-12-11_1340, screen 4): a box says so over the
   * note, which is greyed out, and Finish goes on without a take. Its
   * button to this computer's way is left out where no speech model runs
   * here (172 a). */
  waiting?: { onUseComputer?: () => void };
}

/** Screen 5: first real dictation into a note; one take (hold or tap) ends it. */
export const TryIt: React.FC<TryItProps> = ({
  progress,
  os,
  finished,
  model,
  ready,
  download,
  onChangeModel,
  onEdit,
  onOpenTerms,
  onBack,
  onArrive,
  onUnfinish,
  onDone,
  onLanded,
  waiting,
}) => {
  const { t, i18n } = useTranslation();
  // DanyWhere: only tapping works where the desktop hands out the keys
  // (Wayland); set once the key test knows it, below.
  const tapOnly = useRef(false);
  const e = useTryEngine({ os, tapOnly });
  const anyDone = e.lessons.hold || e.lessons.tap;
  const { languages, atLogin, set, names, terms } = useOnboardingStore();
  // DanyWhere: the names exercise after both ways (`firstTerms.ts`).
  const termsWay = useTermsWay();
  const exercise = namesDue(termsWay, !e.todo, names);
  const suggestion = useAccountName(exercise);
  const notFound = useTermsNotFound(exercise ? termsWay : null, terms);
  const { refreshAudioDevices, getSetting } = useSettings();

  // The mic list isn't loaded until onboarding ends; load it for the picker.
  const silent = e.result.kind === "silent";
  useEffect(() => {
    if (silent) refreshAudioDevices();
  }, [silent, refreshAudioDevices]);
  const name = model?.name ?? "";

  const seconds = (s: number) =>
    t("onboarding.try.seconds", {
      value: new Intl.NumberFormat(i18n.language, {
        minimumFractionDigits: s < 10 ? 1 : 0,
        maximumFractionDigits: s < 10 ? 1 : 0,
      }).format(s),
    });

  /* ---------- the move into All set ---------- */

  // Owned here once mounted: `finished` only says where a fresh mount opens.
  const [stage, setStage] = useState<Stage>(finished ? "set" : "try");
  const [how, setHow] = useState<How>("five");
  // Only after the flight, not on a relaunch.
  const [caught, setCaught] = useState(false);
  // Fade the title only after a swap; on arrival Demo's transition carries it.
  const [swapped, setSwapped] = useState(false);
  // DanyWhere: the names exercise that comes after setting up
  // post-processing ends in All set while this stays mounted: the step
  // turns `done` on landing, and All set opens here.
  const [wasFinished, setWasFinished] = useState(finished);
  if (finished !== wasFinished) {
    setWasFinished(finished);
    if (finished) {
      setStage("set");
      setSwapped(true);
    }
  }
  const [tail, setTail] = useState<number>();
  const screen = useRef<HTMLDivElement>(null);
  const tray = useRef<HTMLSpanElement>(null);
  const glove = useRef<HTMLButtonElement>(null);

  const start = (by: How) => {
    if (stage !== "try") return;
    // DanyWhere: going on while the names exercise shows (the glove)
    // counts as done: after Back it doesn't come again.
    const progress = useOnboardingStore.getState().names;
    if (exercise && !namesOver(progress))
      set({ names: { ...progress, stage: "done" } });
    setHow(by);
    setSwapped(true);
    if (prefersReducedMotion()) {
      if (onLanded) {
        onLanded();
        return;
      }
      setStage("set");
      onArrive();
      return;
    }
    setStage(by === "auto" ? "windup" : "five");
  };

  // The last take finishes it automatically.
  const finale = e.result.kind === "finale";
  useEffect(() => {
    if (!finale) return;
    e.dismiss();
    // DanyWhere: the names exercise comes first; it ends the step itself.
    if (!exercise) start("auto");
  }, [finale]);

  // DanyWhere: a take of the name: what it wrote is in the note.
  const extra = e.result.kind === "extra" ? e.result : null;
  useEffect(() => {
    if (!extra) return;
    e.dismiss();
    if (!exercise || !extra.text) return;
    if (names.stage !== "say" && names.stage !== "again") return;
    set({ names: afterTake(names, extra.text) });
  }, [extra]);

  useEffect(() => {
    if (stage !== "windup" && stage !== "five") return;
    const next = setTimeout(
      () => setStage(stage === "windup" ? "five" : "fly"),
      // Take off on the slap; its settle plays during the flight.
      stage === "windup" ? WINDUP_MS : how === "skip" ? 220 : 260,
    );
    return () => clearTimeout(next);
  }, [stage, how]);

  // Fly the glove into the tray icon: straight up on macOS, else a hop down.
  useLayoutEffect(() => {
    if (stage !== "fly") return;
    // DanyWhere: with a screen before All set, the step changes on landing.
    const land = () => (onLanded ? onLanded() : setStage("set"));
    if (!onLanded) onArrive();
    const el = glove.current;
    const from = el?.getBoundingClientRect();
    const to = tray.current?.getBoundingClientRect();
    if (!el || !from || !to) {
      land();
      return;
    }
    const dx = to.left + to.width / 2 - (from.left + from.width / 2);
    const dy = to.top + to.height / 2 - (from.top + from.height / 2);
    const s = to.height / from.height;
    const at = (x: number, y: number, scale: number) =>
      `translate(${x}px, ${y}px) scale(${scale})`;
    const legs: Keyframe[] =
      os === "macos"
        ? [
            {
              transform: at(0, 0, 1),
              opacity: 1,
              easing: "cubic-bezier(0.35, 0, 0.15, 1)",
            },
          ]
        : [
            {
              transform: at(0, 0, 1),
              opacity: 1,
              easing: "cubic-bezier(0.33, 1, 0.68, 1)",
            },
            {
              transform: at(dx * 0.4, Math.min(dy, 0) - 40, 0.7),
              opacity: 1,
              offset: 0.32,
              easing: "cubic-bezier(0.32, 0, 0.67, 0)",
            },
          ];
    const flight = el.animate(
      [
        ...legs,
        { opacity: 1, offset: FADE_FROM },
        { transform: at(dx, dy, s), opacity: 0 },
      ],
      { duration: FLIGHT_MS, fill: "both" },
    );
    const landing = setTimeout(() => {
      setCaught(true);
      land();
    }, FLIGHT_MS);
    return () => {
      clearTimeout(landing);
      flight.cancel();
    };
  }, [stage]);

  // The panel's tail points at the icon, wherever the bar puts it.
  useLayoutEffect(() => {
    if (stage !== "set") return;
    const box = screen.current?.getBoundingClientRect();
    const icon = tray.current?.getBoundingClientRect();
    if (!box || !icon) return;
    const rtl = document.documentElement.dir === "rtl";
    const mid = icon.left + icon.width / 2;
    const fromEnd = rtl ? mid - box.left : box.right - mid;
    // The panel's inset comes from tryit.css (--try-panel-end).
    const end =
      parseFloat(
        getComputedStyle(screen.current!).getPropertyValue("--try-panel-end"),
      ) || 0;
    setTail(Math.max(24, fromEnd - end));
  }, [stage, os]);

  const moving = stage === "windup" || stage === "five" || stage === "fly";
  const after = stage === "fly" || stage === "set";
  const fived = (stage === "five" || stage === "fly") && how !== "skip";

  /* ---------- changing the shortcut ---------- */

  const bubble = useRef<HTMLDivElement>(null);
  // The "Change" tip, placed over the keys from the bubble's corner.
  const [tip, setTip] = useState<{ x: number; y: number } | null>(null);
  const placeTip = (el: HTMLElement | null) => {
    const box = bubble.current?.getBoundingClientRect();
    if (!el || !box) return setTip(null);
    const keys = el.getBoundingClientRect();
    setTip({ x: keys.left + keys.width / 2 - box.left, y: keys.top - box.top });
  };
  const { capturing, partial } = e.capture;
  const captureHint = captureHintKey(partial);
  const keysLabel = keycapLabel(e.shortcut, os, t);

  /* ---------- DanyWhere: the key test ---------- */

  // DanyWhere: waiting for the server, Finish goes on without a take.
  const waits = !!waiting && stage === "try";
  // Asked only while a way is still to do, and nothing else is going on.
  const testing = !!e.todo && stage === "try" && !waits && !capturing;
  const keyTest = useKeyTest({
    os,
    shortcut: e.shortcut || null,
    bindingId: e.captureId,
    waits: !testing,
    preview: e.preview,
  });
  tapOnly.current = keyTest.reason?.unheard.kind === "desktop";
  // DanyWhere: the last screen says what the practised keys do, by what is
  // so (`doneHow`).
  const doneHowKey =
    DONE_HOW_KEY[
      doneHow(
        {
          end_keys: getSetting("end_keys"),
          hold_keys: getSetting("hold_keys"),
          post_process_mode: getSetting("post_process_mode"),
          post_process_setup: getSetting("post_process_setup"),
          server_post_processing: getSetting("server_post_processing"),
          server_address: getSetting("server_address"),
          server_enabled: getSetting("server_enabled"),
          server_kind: getSetting("server_kind"),
          sharplight_address: getSetting("sharplight_address"),
        },
        e.shortcut,
        tapOnly.current,
      )
    ];
  // Holding is asked for where it can work; else a second tap.
  const todoKey =
    e.todo === "hold"
      ? tapOnly.current
        ? "onboarding.try.tapOnceMore"
        : "onboarding.try.hold"
      : "onboarding.try.tapNext";
  const keyProblem = useKeyProblem({
    view: keyTest.view,
    heard: keyTest.heard,
    reason: keyTest.reason,
    os,
    onChooseKeys: () => void e.capture.start(),
  });
  // On Linux the overlay is off out of the box where it would be an
  // ordinary window (`overlay_look::is_ordinary_window`).
  const overlayOff = os === "linux" && getSetting("overlay_style") === "none";
  const heardNote =
    keyTest.view.kind === "heard" ? (
      <HeardLine heldMs={keyTest.view.heldMs} overlayOff={overlayOff} />
    ) : null;

  /* ---------- what the glove says ---------- */

  /* ---------- DanyWhere: the names exercise ---------- */

  const endNames = (stage: "done" | "skipped") => {
    set({ names: { ...names, stage } });
    start("five");
  };
  const nameTools = exercise && termsWay && (
    <NameTools
      way={termsWay}
      names={names}
      terms={terms}
      suggestion={suggestion}
      onRight={() => set({ names: nameRight(names) })}
      onWrong={() => set({ names: { ...names, stage: "fix" } })}
      onFixed={(spelling) => {
        const fixed = nameFixed(names, terms, spelling);
        if (!fixed) return;
        set({ names: fixed.names });
        void setSetupTerms(fixed.terms);
      }}
      onAdd={(text) => void setSetupTerms(withTerms(terms, text))}
      onRemove={(term) => {
        if (term === names.fixed) set({ names: { ...names, fixed: null } });
        void setSetupTerms(terms.filter((t) => t !== term));
      }}
      onAgain={() => {
        set({ names: { ...names, stage: "again" } });
        e.field.current?.focus({ preventScroll: true });
      }}
      onDone={() => endNames("done")}
      onSkip={() => endNames("skipped")}
    />
  );

  const said = ((): Say => {
    if (moving && how === "auto")
      return {
        shape: "instruction",
        id: "giveFive",
        line: t("onboarding.try.giveFive"),
        mood: "cheer",
      };
    const instruction = (
      key: string,
    ): Extract<Say, { shape: "instruction" }> => ({
      shape: "instruction",
      id: key,
      line: (
        <Trans
          i18nKey={key}
          components={{
            keys: (
              <LineKeys
                binding={e.shortcut}
                os={os}
                pressed={e.keysDown}
                onChange={e.phase === "idle" ? e.capture.start : undefined}
                onTip={placeTip}
                label={t("onboarding.try.changeKeys", { keys: keysLabel })}
              />
            ),
          }}
        />
      ),
      // Only used while idle (see data-mood).
      mood: "point",
    });
    if (capturing)
      return {
        shape: "instruction",
        id: captureHint,
        line: (
          <>
            {t(captureHint)}{" "}
            <CapturedKeys
              partial={partial}
              osType={os}
              size="line"
              className="try-keys"
              slotClassName="try-slot"
            />
            <TextLink className="try-cancel" onClick={e.capture.cancel}>
              {t("onboarding.demo.cancel")}
            </TextLink>
          </>
        ),
        mood: "point",
      };
    // Only a noticeable wait replaces the (dimmed) line.
    if (e.phase === "typing" && e.waiting)
      return instruction("onboarding.try.watch");
    // Keys down: wait until hold vs. tap is known so the bubble changes once.
    if (e.phase !== "idle" && e.take)
      return instruction(
        e.take === "tap" ? "onboarding.try.tapAgain" : "onboarding.try.letGo",
      );

    // DanyWhere: past the take of the name, a take into a field is no
    // problem.
    const r =
      exercise &&
      names.stage !== "say" &&
      names.stage !== "again" &&
      e.result.kind === "nothingTyped"
        ? ({ kind: "none" } as const)
        : e.result;
    // DanyWhere: Skip stays while the take of the name went wrong.
    const skipToo =
      exercise && (names.stage === "say" || names.stage === "again")
        ? nameTools
        : undefined;
    switch (r.kind) {
      case "done":
        return r.way === "hold"
          ? {
              shape: "outcome",
              id: "doneHold",
              line: t("onboarding.try.doneHold"),
              sub: t("onboarding.try.doneHoldNext"),
              mood: "cheer",
            }
          : {
              shape: "outcome",
              id: "doneTap",
              line: t("onboarding.try.doneTap"),
              sub: t(
                tapOnly.current
                  ? "onboarding.try.doneTapOnlyNext"
                  : "onboarding.try.doneTapNext",
              ),
              mood: "cheer",
            };
      // Silent mic: offer the picker inline, keeping focus in the note.
      case "silent":
        return {
          shape: "problem",
          id: "silent",
          line: t("onboarding.try.silent"),
          sub: (
            <>
              {t("onboarding.try.silentSub")}
              <div
                className="try-mic-pick"
                aria-live="off"
                onMouseDown={(ev) => ev.preventDefault()}
              >
                <MicrophoneDropdown
                  ariaLabel={t("settings.sound.microphone.title")}
                  placement="above"
                  tone="neutral"
                  onPicked={() => {
                    e.dismiss();
                    e.field.current?.focus({ preventScroll: true });
                  }}
                />
              </div>
            </>
          ),
          mood: "oops",
          tools: skipToo,
        };
      case "nothingTyped":
      case "noWords":
        return {
          shape: "problem",
          id: r.kind,
          line: t(`onboarding.try.${r.kind}`),
          sub: t(`onboarding.try.${r.kind}Sub`),
          mood: "oops",
          tools: skipToo,
        };
    }
    // DanyWhere: keys that didn't arrive, beside the instruction.
    if (testing && keyProblem?.alone)
      return {
        shape: "problem",
        id: keyProblem.id,
        line: keyProblem.line,
        sub: keyProblem.sub,
        mood: "oops",
        tools: <div className="try-key-tools">{keyProblem.tools}</div>,
      };
    if (testing && keyProblem && e.todo)
      return {
        ...instruction(todoKey),
        id: keyProblem.id,
        mood: "oops",
        tint: "problem",
        note: (
          <span className="try-key-test" data-key-test="problem">
            <span className="try-key-problem">{keyProblem.line}</span>
            {keyProblem.sub && <span>{keyProblem.sub}</span>}
          </span>
        ),
        tools: <div className="try-key-tools">{keyProblem.tools}</div>,
      };
    // DanyWhere: the names exercise, once both ways are done.
    if (exercise && termsWay && termsWay.help !== "nothing") {
      switch (names.stage) {
        case "say":
        case "again":
          return {
            ...instruction(
              names.stage === "say"
                ? "onboarding.names.say"
                : "onboarding.names.sayAgain",
            ),
            tools: nameTools,
          };
        case "check":
          return {
            shape: "outcome",
            id: "nameCheck",
            line: t("onboarding.names.check"),
            sub: names.heard
              ? t("onboarding.names.wrote", { text: names.heard })
              : null,
            mood: "ready",
            tools: nameTools,
          };
        case "fix":
          return {
            shape: "outcome",
            id: "nameFix",
            line: t("onboarding.names.fixLine"),
            sub: null,
            mood: "point",
            tools: nameTools,
          };
        case "terms":
          return {
            shape: "outcome",
            id: names.rightAgain
              ? "nameRightAgain"
              : terms.length === 0
                ? "nameRight"
                : "nameTerms",
            line: t(termsLineKey(termsWay.help, names, terms)),
            sub:
              notFound.length > 0 ? (
                <>
                  {t("onboarding.names.privacy")}
                  <span className="try-names-unfound">
                    {t("onboarding.names.notFound", {
                      terms: new Intl.ListFormat(i18n.language, {
                        type: "conjunction",
                      }).format(notFound),
                    })}
                  </span>
                </>
              ) : (
                t("onboarding.names.privacy")
              ),
            mood: "cheer",
            tools: nameTools,
          };
      }
    }
    // Both already done (back from All set, or a relaunch).
    if (!e.todo)
      return {
        shape: "outcome",
        id: "ask",
        line: t("onboarding.try.giveFive"),
        sub: (
          <Button
            variant="primary"
            size="md"
            className="try-five"
            // The cursor stays in the note.
            onMouseDown={(ev) => ev.preventDefault()}
            onClick={() => start("five")}
            disabled={stage !== "try"}
          >
            <TrayIcon state="idle" size={16} />
            {t("onboarding.try.highFive")}
          </Button>
        ),
        mood: "ready",
      };
    return instruction(todoKey);
  })();

  // DanyWhere: the time the keys were held stays under the line until the
  // next take, but not over the names exercise's controls.
  const say: Say =
    said.note || said.tools || !heardNote || moving
      ? said
      : { ...said, note: heardNote };

  // Hide the tip on a new line, a take, or capture.
  useEffect(() => setTip(null), [say.id, e.phase, capturing]);

  // Skip before any take (dictation may not work here yet), Finish after one,
  // none once both are done (the bubble has the button), Done on All set.
  const hint = after ? (
    // On Linux, working here doesn't guarantee it works in other apps.
    os === "linux" ? (
      <LinuxGuide i18nKey="onboarding.linux.done" />
    ) : (
      t("onboarding.done.hint", { workflow: t("sidebar.workflow") })
    )
  ) : !anyDone && os === "linux" ? (
    <LinuxGuide i18nKey="onboarding.linux.tryIt" />
  ) : (
    ""
  );
  const primary = after ? (
    <Button variant="primary" size="lg" onClick={onDone}>
      {t("onboarding.done.finish")}
    </Button>
  ) : waits ? (
    <Button variant="primary" size="lg" onClick={() => start("skip")}>
      {t("onboarding.try.finish")}
    </Button>
  ) : stage !== "try" || !e.todo ? null : (
    <Button
      variant="outline"
      size="lg"
      onClick={() => start(anyDone ? "five" : "skip")}
    >
      {t(anyDone ? "onboarding.try.finish" : "onboarding.try.skip")}
    </Button>
  );

  const isMac = os === "macos";

  return (
    <OnboardingShell
      progress={progress}
      onBack={
        stage === "set"
          ? () => {
              setStage("try");
              setCaught(false);
              onUnfinish();
            }
          : stage === "try"
            ? onBack
            : undefined
      }
      hint={hint}
      primary={primary}
    >
      <div className="try-main" data-stage={stage}>
        <ScreenTitle
          key={after ? "done" : "try"}
          className={swapped ? "try-swap" : ""}
        >
          {t(after ? "onboarding.done.title" : "onboarding.try.title")}
        </ScreenTitle>
        <ScreenSub
          key={after ? "done-sub" : "try-sub"}
          className={swapped ? "try-swap" : ""}
        >
          {after ? (
            <>
              {t(
                isMac
                  ? "onboarding.done.placeMac"
                  : "onboarding.done.placeTray",
              )}{" "}
              <Trans
                i18nKey={doneHowKey}
                components={{
                  keys: (
                    <Keycaps
                      className="try-sub-keys"
                      binding={e.shortcut}
                      osType={os}
                      size="line"
                      pressed={e.keysDown}
                    />
                  ),
                }}
              />
            </>
          ) : (
            t("onboarding.try.subtitle")
          )}
        </ScreenSub>
        <div
          ref={screen}
          className="try-screen"
          data-os={isMac ? "mac" : "win"}
        >
          <DesktopBar
            os={os}
            size="try"
            state={
              e.phase === "listening"
                ? "recording"
                : e.phase === "typing"
                  ? "transcribing"
                  : "idle"
            }
            trayRef={tray}
            caught={caught}
          />
          <div
            className={`try-notes ${waits ? "pointer-events-none opacity-40" : ""}`}
            aria-hidden={waits || undefined}
            // A click anywhere in the window puts the cursor in the note.
            onMouseDown={(ev) => {
              if (ev.target === e.field.current) return;
              ev.preventDefault();
              e.field.current?.focus();
            }}
          >
            <WindowBar size="lg" title={t("onboarding.demo.apps.notes")} />
            <div className="try-note">
              <p className="try-note-title">{t("onboarding.demo.noteTitle")}</p>
              <textarea
                data-not-a-draft
                ref={e.field}
                className="try-note-page"
                placeholder={t("onboarding.try.placeholder")}
                aria-label={t("onboarding.try.noteLabel")}
                spellCheck={false}
              />
            </div>
          </div>

          {waits && (
            <div
              data-try-waiting=""
              role="status"
              className="absolute inset-x-[40px] top-1/2 z-10 -translate-y-1/2 rounded-panel border border-line-strong bg-background px-5 py-4 text-start text-small shadow-lg"
            >
              <p className="m-0 flex items-center gap-[8px] font-semibold text-warning">
                <Clock
                  aria-hidden="true"
                  className="size-[16px] shrink-0"
                  strokeWidth={2.25}
                />
                {t("onboarding.server.waiting")}
              </p>
              <p className="mt-[6px] mb-0 text-text">
                {t("onboarding.try.waitingLine")}
              </p>
              <p className="mt-[2px] mb-0 text-ink-2">
                {t("onboarding.try.waitingFinish")}
              </p>
              {waiting?.onUseComputer && (
                <Button
                  variant="secondary"
                  size="sm"
                  className="mt-[12px]"
                  onClick={waiting.onUseComputer}
                >
                  {t("onboarding.signIn.useComputer")}
                </Button>
              )}
            </div>
          )}

          {stage !== "set" && (
            <div
              className={`try-guide ${waits ? "pointer-events-none opacity-40" : ""}`}
              aria-hidden={waits || undefined}
            >
              <button
                ref={glove}
                type="button"
                className="try-glove"
                data-mood={
                  stage === "windup"
                    ? "windup"
                    : moving
                      ? "cheer"
                      : e.phase === "idle"
                        ? say.mood
                        : "listen"
                }
                data-how={how}
                aria-label={t("onboarding.done.highFiveLabel")}
                onMouseDown={(ev) => ev.preventDefault()}
                // Finishes when both ways are done; otherwise just a slap.
                onClick={() =>
                  stage === "try" && !e.todo ? start("five") : e.slap()
                }
              >
                <span className="try-pose">
                  <Mascot
                    key={fived ? "finale" : e.fives}
                    size={88}
                    animation={fived || e.fives ? "slap" : "wave"}
                  />
                </span>
                {(fived || e.fives > 0) && (
                  <span
                    key={fived ? "burst-finale" : `burst-${e.fives}`}
                    aria-hidden="true"
                    className="pointer-events-none absolute start-1/2 -top-[22px] -ms-[20px] animate-burst opacity-0"
                  >
                    <svg
                      viewBox="0 0 60 60"
                      width="40"
                      height="40"
                      className="block fill-none stroke-background-ui"
                      strokeWidth="4"
                      strokeLinecap="round"
                    >
                      <path d="M30 22V6M40 26l10-10M20 26 10 16" />
                    </svg>
                  </span>
                )}
              </button>
              <div
                ref={bubble}
                className={`try-bubble ${stage === "five" || stage === "fly" ? "try-leaving" : ""}`}
                data-shape={
                  say.shape === "instruction" && say.tint ? say.tint : say.shape
                }
                data-names={
                  say.tools && !say.id.startsWith("key")
                    ? names.stage
                    : undefined
                }
              >
                <EasedSize wide={!!say.tools}>
                  <div
                    className="try-say"
                    data-dim={(e.phase === "typing" && !e.waiting) || undefined}
                  >
                    {/* DanyWhere: only the words are read out when they
                        change; the names exercise's controls stand after. */}
                    <div role="status" aria-live="polite">
                      <p key={`line:${say.id}`} className="try-say-main">
                        {say.line}
                      </p>
                      {say.shape !== "instruction" && say.sub != null && (
                        <div
                          key={`sub:${say.id}`}
                          className={`try-say-sub ${say.id === "ask" ? "try-ask" : ""}`}
                        >
                          {say.sub}
                        </div>
                      )}
                      {say.note && (
                        <div key={`note:${say.id}`} className="try-say-note">
                          {say.note}
                        </div>
                      )}
                    </div>
                    {say.tools && (
                      <div key={`tools:${say.id}`} className="try-names">
                        {say.tools}
                      </div>
                    )}
                  </div>
                </EasedSize>
                {tip && (
                  <span
                    className="try-tip"
                    aria-hidden="true"
                    style={{ left: tip.x, top: tip.y }}
                  >
                    {t("onboarding.demo.change")}
                  </span>
                )}
              </div>
            </div>
          )}

          {stage === "set" && tail != null && (
            <TrayPanel
              os={os}
              languages={languages}
              modelName={name}
              ready={ready}
              download={download}
              shortcut={e.shortcut}
              keysDown={e.keysDown}
              capture={e.capture}
              atLogin={atLogin}
              onAtLogin={(on) => set({ atLogin: on })}
              onChangeLanguages={() => onEdit("welcome")}
              onChangeModel={() => onEdit("model")}
              terms={terms.length}
              termsHelp={termsWay?.help ?? null}
              onOpenTerms={onOpenTerms}
              tailAt={tail}
            />
          )}
        </div>
        {/* Always reserves its height so the screen doesn't jump. */}
        <div className="try-after">
          {e.slowWait != null && (
            <span>
              <Trans
                i18nKey="onboarding.try.slowLine"
                values={{ name, wait: seconds(e.slowWait) }}
                // Not <link>: it's a void element in HTML.
                components={{
                  faster: (
                    <TextLink
                      onClick={after ? () => onEdit("model") : onChangeModel}
                    />
                  ),
                }}
              />
            </span>
          )}
        </div>
      </div>
    </OnboardingShell>
  );
};
