import React from "react";
import { useTranslation } from "react-i18next";
import { DoneMark } from "../../../shared/DoneMark";
import { ownRunIn } from "@/lib/bidi";
import { localModelName } from "@/lib/postProcessSetup/localModels";
import type { ProviderBesideServer } from "@/lib/postProcessSetup/serverModel";
import { useLocalModelList } from "@/stores/localModelStore";
import { CardLine, SetupCard } from "./SetupCard";

const KEY = "settings.postProcessing.setup.server";

/**
 * DanyWhere (user, 2026-12-08): the setup while a model of a DanyWhere
 * server's own post-processes (`serverModelInUse`): that post-processing is
 * set up and who does it, for every profile, whatever provider is or isn't
 * set up below it. It says what the settings say; whether the server offers
 * the model right now, the row "Post-Processing on the Server" tells. The
 * defaults' page shows it above the setup, a profile's page above its
 * provider.
 */
export const ServerModelCard: React.FC<{ modelId: string }> = ({ modelId }) => {
  const { t } = useTranslation();
  // The server names its models by ids; the app has a name for those it
  // could run itself, as the row "Post-Processing on the Server" names them.
  const name = localModelName(useLocalModelList(), modelId);
  // In a title written from right to left, the name is a run of its own.
  const written = t(`${KEY}.connectedTitle`, { model: "" });
  return (
    <SetupCard
      icon={<DoneMark />}
      title={t(`${KEY}.connectedTitle`, { model: ownRunIn(written, name) })}
    >
      <CardLine>{t(`${KEY}.connectedBody`)}</CardLine>
    </SetupCard>
  );
};

/** The sentence of each role, by its key. */
const ROLE_KEYS: Record<ProviderBesideServer, string> = {
  steps_in: "providerStepsIn",
  not_asked: "providerNotAsked",
};

/**
 * DanyWhere (user, 2026-12-08, "92: a"): what a provider that is set up is
 * for while a model of the server's own post-processes
 * (`providerBesideServer`): it steps in when the server doesn't
 * post-process, or it isn't asked to post-process dictations (the LLM
 * check of the word lists asks it even then). `provider` is the
 * provider as the place around the sentence names it: its name, or the
 * model on this computer.
 */
export const ProviderBesideServerLine: React.FC<{
  role: ProviderBesideServer;
  provider: string;
}> = ({ role, provider }) => {
  const { t } = useTranslation();
  const key = `${KEY}.${ROLE_KEYS[role]}`;
  // In a sentence written from right to left, the name is a run of its own.
  const written = t(key, { provider: "" });
  return (
    <CardLine>{t(key, { provider: ownRunIn(written, provider) })}</CardLine>
  );
};
