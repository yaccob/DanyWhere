import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { PostProcessSetup } from "../../settings/post-processing/setup/PostProcessSetup";
import { serverModelInUse } from "@/lib/postProcessSetup/serverModel";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { OnboardingShell, ScreenHeader, ScreenMain } from "../OnboardingShell";

interface PostProcessSetupScreenProps {
  progress: { index: number; count: number };
  onBack: () => void;
  /** "Later", or "Continue" once a way is set up. */
  onLeave: () => void;
  /** Debug preview: nothing is set up or saved. */
  preview?: boolean;
  /** On the server's way: whether the server lets him in yet. */
  server?: { letIn: boolean };
}

/**
 * DanyWhere: onboarding's screen "Improve your texts" (sidecar qa
 * 2026-11-26_1840, section 5: at the first installation, as the last
 * screen, with "Later"). The same questions and ways as the page "Post
 * Process"; "Later" is the most prominent button until a way works, then
 * "Continue". A model of a DanyWhere server's own that post-processes is
 * such a way.
 */
export const PostProcessSetupScreen: React.FC<PostProcessSetupScreenProps> = ({
  progress,
  onBack,
  onLeave,
  preview = false,
  server,
}) => {
  const { t } = useTranslation();
  const providerReady = usePostProcessSetupStore(
    (s) => s.status?.readiness === "ready",
  );
  // DanyWhere (user, 2026-12-08): a model of a DanyWhere server's own
  // post-processes without any provider, so it counts as set up too.
  const serverModel = useSettingsStore((s) => serverModelInUse(s.settings));
  // DanyWhere (253 a): on the server's way, before the server lets him in,
  // nothing is to be set up here: the app chooses the server's model once
  // it does (`server_post_process_choice`), so nothing is put off either.
  const serverWillDoIt =
    server !== undefined &&
    !server.letIn &&
    serverModel === null &&
    !providerReady;
  const ready = providerReady || serverModel !== null || serverWillDoIt;
  // The server does it, or will: the sub says so instead of the questions.
  const serverDoesIt = serverModel !== null || serverWillDoIt;
  const putOff = usePostProcessSetupStore((s) => s.putOff);

  const leave = async () => {
    if (!ready) await putOff(preview);
    onLeave();
  };

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      hint={ready ? "" : t("onboarding.postProcessSetup.laterHint")}
      primary={
        <Button variant="primary" size="lg" onClick={() => void leave()}>
          {t(
            ready
              ? "onboarding.shell.continue"
              : "onboarding.postProcessSetup.later",
          )}
        </Button>
      }
    >
      <ScreenMain
        layout="top"
        header={
          <ScreenHeader
            title={t("onboarding.postProcessSetup.title")}
            sub={t(
              server && serverDoesIt
                ? "onboarding.postProcessSetup.subServer"
                : "onboarding.postProcessSetup.sub",
            )}
          />
        }
      >
        <div className="min-h-0 w-full flex-1 overflow-y-auto rounded-panel border border-line-strong">
          <PostProcessSetup
            place="onboarding"
            inert={preview}
            server={server}
          />
        </div>
      </ScreenMain>
    </OnboardingShell>
  );
};
