import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { Radio } from "../../ui/Radio";
import { OnboardingShell, ScreenHeader, ScreenMain } from "../OnboardingShell";
import type { Way } from "../serverWay";
import type { RightPackage } from "@/bindings";
import { WrongPackageNotice } from "../../shared/WrongPackageNotice";

interface WhereProps {
  progress: { index: number; count: number };
  /** The card that is chosen now; none while the choice waits for the
   * answer whether this computer is strong enough, and Continue waits. */
  chosen: Way | null;
  /** The card the choice started on: it says it is recommended. */
  recommended: Way | null;
  /** The server is known not to write these languages (names, in a list
   * already): its card is greyed out and says so. Empty: it can be chosen. */
  serverLacks: string | null;
  /** The model this computer's way downloads, by name and size. */
  download: { name: string; size: string } | null;
  /** The live preview shows words on this computer; null while unknown. */
  liveHere: boolean | null;
  /** DanyWhere's own post-processing model runs on this computer. */
  ownModelHere: boolean;
  /** Why no speech model runs on this computer (172 a), as a text: this
   * computer's card is greyed out and says so, and the server's stays
   * open even where it lacks a language. Null: speech models run here. */
  computerLacks: string | null;
  /** The right package, where DanyWhere runs in the one for another
   * processor (`get_right_package`): said above the choice. */
  wrongPackage?: RightPackage | null;
  onChoose: (way: Way) => void;
  onBack: () => void;
  onContinue: () => void;
}

/**
 * DanyWhere: screen "Where should your speech become text?", right after
 * the languages (sidecar qa 2026-12-11_1340_onboarding-mit-server-skizze,
 * screens 1 and 1b). Two cards: DanyWhere's server, where nothing is
 * downloaded and the person signs in, and this computer, which downloads a
 * speech model as before. Continue goes the chosen way.
 */
export const Where: React.FC<WhereProps> = ({
  progress,
  chosen,
  recommended,
  serverLacks,
  download,
  liveHere,
  ownModelHere,
  computerLacks,
  wrongPackage = null,
  onChoose,
  onBack,
  onContinue,
}) => {
  const { t } = useTranslation();
  const computerOff = computerLacks !== null;
  // With no speech model here the server is the only way, lacking or not.
  const serverOff = serverLacks !== null && !computerOff;

  const features = (live: boolean, improves: boolean) => {
    const words = [
      live && t("onboarding.where.liveWords"),
      improves && t("onboarding.where.improves"),
    ].filter((w): w is string => !!w);
    return words.length ? (
      <span className="text-small font-medium text-background-ui">
        {words.join(" · ")}
      </span>
    ) : null;
  };

  const card = (way: Way, name: string, body: React.ReactNode, off = false) => {
    const on = chosen === way;
    return (
      <button
        type="button"
        role="radio"
        aria-checked={on}
        aria-disabled={off || undefined}
        disabled={off}
        onClick={() => onChoose(way)}
        className={`flex w-full min-w-0 cursor-pointer items-start gap-[12px] rounded-panel border-[1.5px] bg-background px-5 py-4 text-start text-small text-text ${
          on
            ? "border-plum-pick"
            : "border-line-strong hover:border-ink-3 hover:bg-wash"
        }`}
      >
        <Radio checked={on} className="mt-[3px]" />
        <span className="flex min-w-0 flex-1 flex-col items-start gap-[4px]">
          <span className="flex w-full min-w-0 flex-wrap items-baseline justify-between gap-x-[12px]">
            <b className="font-display text-name font-[650] leading-[1.2] tracking-[-0.01em]">
              {name}
            </b>
            {recommended === way && !off && (
              <span className="text-label font-semibold text-moss">
                {t("onboarding.where.recommended")}
              </span>
            )}
          </span>
          {body}
        </span>
      </button>
    );
  };

  const server = card(
    "server",
    t("onboarding.where.server.name"),
    serverOff ? (
      <span className="text-small text-warning">
        {t("onboarding.where.server.missing", { languages: serverLacks })}
      </span>
    ) : (
      <>
        <span className="text-ink-2">{t("onboarding.where.server.line")}</span>
        {features(true, true)}
        <span className="text-ink-3">
          {t("onboarding.where.server.testers")}
        </span>
        {serverLacks !== null && (
          <span className="text-small text-warning">
            {t("onboarding.where.server.missing", { languages: serverLacks })}
          </span>
        )}
      </>
    ),
    serverOff,
  );

  const local = card(
    "local",
    t("onboarding.where.local.name"),
    computerOff ? (
      <span className="text-ink-2">{computerLacks}</span>
    ) : (
      <>
        <span className="text-ink-2">
          {download
            ? t("onboarding.where.local.download", download)
            : t("onboarding.where.local.downloadAny")}{" "}
          {t("onboarding.where.local.stays")}
        </span>
        {features(liveHere === true, ownModelHere)}
        {liveHere === false && (
          <span className="text-ink-3">
            {t("onboarding.where.local.noLive")}
          </span>
        )}
      </>
    ),
    computerOff,
  );

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      primary={
        <Button
          variant="primary"
          size="lg"
          onClick={onContinue}
          disabled={chosen === null}
        >
          {t("onboarding.shell.continue")}
        </Button>
      }
    >
      <ScreenMain
        align="stretch"
        header={
          <ScreenHeader
            title={t("onboarding.where.title")}
            sub={t("onboarding.where.sub")}
          />
        }
      >
        {wrongPackage && (
          <div className="mb-[10px] w-full flex-none">
            <WrongPackageNotice right={wrongPackage} />
          </div>
        )}
        <div
          role="radiogroup"
          aria-label={t("onboarding.where.label")}
          className="flex w-full flex-none flex-col gap-[10px]"
        >
          {server}
          {local}
        </div>
      </ScreenMain>
    </OnboardingShell>
  );
};
