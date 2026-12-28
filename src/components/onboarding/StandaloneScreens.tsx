import React, { useEffect, useRef, useState } from "react";
import { forHere } from "@/lib/modelChoice";
import { useSettings } from "@/hooks/useSettings";
import { useModelStore } from "@/stores/modelStore";
import { clearOnboardingProgress, useOnboardingStore } from "./onboardingStore";
import { usePermissions } from "./usePermissions";
import { useOnboardingModels } from "./useOnboardingModels";
import { downloadPick } from "./downloadPick";
import { Permissions } from "./screens/Permissions";
import { Model } from "./screens/Model";
import { InsertDirectly } from "./screens/InsertDirectly";
import { ServerOffer } from "./screens/ServerOffer";
import type { ServerOffer as Offer } from "@/bindings";

/** Onboarding screens reused later: a revoked permission, a retired model,
 * DanyWhere's input method, DanyWhere's server. */

export const ReturningPermissions: React.FC<{ onComplete: () => void }> = ({
  onComplete,
}) => {
  const permissions = usePermissions(false);
  if (!permissions.checked) return null;
  return <Permissions permissions={permissions} onContinue={onComplete} />;
};

/** DanyWhere: the one-time guide to the input method for an installation
 * that chose to go without Accessibility before the input method existed:
 * onboarding's Insert Directly on its own. Leaving it marks it as seen. */
export const ReturningInputMethodGuide: React.FC<{
  onComplete: () => void;
}> = ({ onComplete }) => <InsertDirectly onLeave={onComplete} />;

/** DanyWhere: the one-time offer to dictate on DanyWhere's server, for an
 * installation from before it that dictates on this computer (the user's
 * 298 b, points 2 and 4): the onboarding's sign-in on its own. */
export const ReturningServerOffer: React.FC<{
  offer: Offer;
  onComplete: () => void;
}> = ({ offer, onComplete }) => (
  <ServerOffer offer={offer} onDone={onComplete} />
);

export const ReplaceModel: React.FC<{
  onBack: () => void;
  /** Called once the new model is downloaded and in use. */
  onComplete: () => void;
}> = ({ onBack, onComplete }) => {
  const { settings } = useSettings();
  const store = useOnboardingStore();
  const models = useOnboardingModels(store.languages);
  const selectModel = useModelStore((s) => s.selectModel);
  // Don't retry a failed select; wait for the next pick.
  const finishing = useRef(false);
  const [attempt, setAttempt] = useState(0);

  // Seed with saved spoken languages, if any.
  useEffect(() => {
    store.reset(false);
    const spoken = settings?.spoken_languages ?? [];
    store.set({
      ...(spoken.length ? { languages: spoken } : {}),
      modelId: null,
      extraModelId: null,
      downloadId: null,
    });
    // Once, on arrival.
  }, []);

  const picked = models.offered.find((m) => m.id === store.downloadId);
  const pickedInfo = picked && models.infoFor(picked);
  const pickedReady = models.downloadState(picked).state === "ready";
  useEffect(() => {
    if (finishing.current || !pickedInfo || !pickedReady) return;
    finishing.current = true;
    // DanyWhere: downloaded to run on this computer (`lib/modelChoice`).
    selectModel(forHere(pickedInfo)).then((ok) => {
      if (!ok) return;
      // Not a first run: leave no onboarding progress behind.
      clearOnboardingProgress();
      onComplete();
    });
  }, [pickedInfo, pickedReady, attempt, selectModel, onComplete]);

  return (
    <Model
      models={models}
      onBack={onBack}
      onChoose={(id) => {
        if (!downloadPick(models, id, store.downloadId)) return;
        finishing.current = false;
        setAttempt((n) => n + 1);
        store.set({
          modelId: id,
          downloadId: id,
        });
      }}
    />
  );
};
