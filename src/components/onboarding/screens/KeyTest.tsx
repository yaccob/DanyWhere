/**
 * DanyWhere: what Try it says of the keys (`keyTest.ts`, `useKeyTest.ts`):
 * how long they were held once DanyWhere heard them, or why they didn't
 * arrive, with what helps. The reasons are the backend's
 * (`danywhere_core::key_test`, of which the keys' own are
 * `danywhere_core::key_choice`'s); the words are here and in
 * `src/lib/keyChoice.ts`.
 */
import React, { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Check, Copy } from "lucide-react";
import type { KeyTestReason } from "@/bindings";
import { useShowManualPage } from "@/hooks/useOpenManual";
import { copyTextTellingFailure } from "@/lib/clipboard";
import { keyChoiceText } from "@/lib/keyChoice";
import { MANUAL_PAGES } from "@/lib/manual";
import type { OSType } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { TextLink } from "../../ui/TextLink";
import { Keycaps } from "../../shared/Keycaps";
import type { KeyTestView } from "../keyTest";

/** The command a desktop's shortcut runs on Wayland (the manual's Linux
 * chapter, "Let your desktop call DanyWhere") where `danywhere` is on the
 * path; the backend names it with the AppImage's path where DanyWhere
 * runs from one (`danywhere_core::key_test::desktop_command`). */
export const DESKTOP_COMMAND = "danywhere --toggle-transcription";

/** What the step says of keys that didn't arrive, in place of the
 * instruction's mood and beside it. */
export interface KeyProblem {
  id: string;
  line: string;
  sub: React.ReactNode;
  tools: React.ReactNode;
  /** The desktop's way on Wayland: it takes the instruction's place, since
   * no keys of DanyWhere's would arrive, and the bubble needs the room. */
  alone: boolean;
}

/**
 * The problem to say now, if any: keys the window saw and DanyWhere didn't
 * hear (`unheard`), a reason known before any press, or nothing for a
 * while. None once DanyWhere heard the keys.
 */
export const useKeyProblem = ({
  view,
  heard,
  reason,
  os,
  onChooseKeys,
}: {
  view: KeyTestView;
  heard: boolean;
  reason: KeyTestReason | null;
  os: OSType;
  onChooseKeys: () => void;
}): KeyProblem | null => {
  const { t } = useTranslation();
  const showManualPage = useShowManualPage();
  if (heard) return null;
  const choose = (
    <Button
      variant="warning"
      size="sm"
      // The cursor stays in the note until the capture takes the keys.
      onMouseDown={(ev) => ev.preventDefault()}
      onClick={onChooseKeys}
    >
      {t("onboarding.keyTest.chooseOther")}
    </Button>
  );
  const desktop = reason?.unheard.kind === "desktop";
  const toolsFor = (found: KeyTestReason | null): React.ReactNode => {
    if (found?.unheard.kind === "desktop")
      return <DesktopWay command={found.unheard.command} />;
    if (found?.unheard.kind === "secure_input")
      return (
        <TextLink onClick={() => showManualPage(MANUAL_PAGES.secureInput)}>
          {t("secureInput.learnMore")}
        </TextLink>
      );
    return choose;
  };
  const subFor = (found: KeyTestReason | null): React.ReactNode => {
    switch (found?.unheard.kind) {
      case "keys":
        return keyChoiceText(found.unheard.problem, t, os);
      case "secure_input":
        return found.unheard.holder
          ? t("secureInput.blockedWithCulprit_one", {
              name: found.unheard.holder,
              count: 1,
            })
          : t("secureInput.blockedNoCulprit_one", { count: 1 });
      default:
        return null;
    }
  };
  if (view.kind === "unheard")
    return {
      id: `keyUnheard:${reason?.unheard.kind ?? "unknown"}`,
      line: desktop
        ? t("onboarding.keyTest.desktop")
        : t("onboarding.keyTest.unheard"),
      sub: subFor(reason),
      tools: toolsFor(reason),
      alone: desktop,
    };
  if (reason?.before_press)
    return {
      id: `keyBefore:${reason.unheard.kind}`,
      line: desktop
        ? t("onboarding.keyTest.desktop")
        : t("onboarding.keyTest.wontArrive"),
      sub: subFor(reason),
      tools: toolsFor(reason),
      alone: desktop,
    };
  if (view.kind === "nothing")
    return {
      id: `keyNothing:${view.seen ?? ""}`,
      line: t("onboarding.keyTest.nothing"),
      sub: view.seen ? (
        <Trans
          i18nKey="onboarding.keyTest.nothingSeen"
          components={{
            keys: (
              <Keycaps
                className="try-keys"
                binding={view.seen}
                osType={os}
                size="line"
              />
            ),
          }}
        />
      ) : (
        t("onboarding.keyTest.nothingNone")
      ),
      tools: choose,
      alone: false,
    };
  return null;
};

/** "Arrived: held for 1.4 s", and on Linux with the overlay off, that it
 * is off and where it is switched on. */
export const HeardLine: React.FC<{
  heldMs: number;
  overlayOff: boolean;
}> = ({ heldMs, overlayOff }) => {
  const { t, i18n } = useTranslation();
  const seconds = new Intl.NumberFormat(i18n.language, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).format(Math.round(heldMs / 100) / 10);
  return (
    <span className="try-key-test" data-key-test="heard">
      <span className="try-key-heard">
        <Check aria-hidden="true" className="size-[14px] shrink-0" />
        {t("onboarding.keyTest.heard", {
          time: t("onboarding.try.seconds", { value: seconds }),
        })}
      </span>
      {overlayOff && (
        <span className="try-key-overlay">
          {t("onboarding.keyTest.overlayOff", {
            // The names the settings show on the way to the overlay.
            path: [
              t("sidebar.areas.defaults"),
              t("sidebar.advanced"),
              t("settings.advanced.groups.output"),
              t("settings.advanced.overlay.style.title"),
            ].join(" › "),
          })}
        </span>
      )}
    </span>
  );
};

/** Wayland: the command for a shortcut of the desktop's, to copy, and
 * where the desktops take it. */
const DesktopWay: React.FC<{ command: string }> = ({ command }) => {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <div className="try-desktop" data-key-test="desktop">
      <p className="m-0">{t("onboarding.keyTest.desktopCommand")}</p>
      <div className="try-desktop-command">
        <code dir="ltr" className="font-mono">
          {command}
        </code>
        <Button
          variant="warning"
          size="sm"
          className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap"
          onMouseDown={(ev) => ev.preventDefault()}
          onClick={async () =>
            setCopied((await copyTextTellingFailure(command)) === "copied")
          }
        >
          {copied ? (
            <Check aria-hidden="true" className="size-[14px]" />
          ) : (
            <Copy aria-hidden="true" className="size-[14px]" />
          )}
          {copied
            ? t("onboarding.keyTest.copied")
            : t("onboarding.keyTest.copy")}
        </Button>
      </div>
      <ul className="try-desktop-where">
        {(["desktopGnome", "desktopKde", "desktopConfig"] as const).map(
          (key) => (
            <li key={key}>
              <Trans
                i18nKey={`onboarding.keyTest.${key}`}
                components={{
                  b: <b />,
                  code: <code dir="ltr" className="font-mono" />,
                }}
              />
            </li>
          ),
        )}
      </ul>
      <p className="m-0">{t("onboarding.keyTest.desktopTaps")}</p>
    </div>
  );
};
