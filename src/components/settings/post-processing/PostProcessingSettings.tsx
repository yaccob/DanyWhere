import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCcw } from "lucide-react";
import type { PostProcessApiFormat, PromptOrderEntry } from "@/bindings";

import { Alert } from "../../ui/Alert";
import {
  Dropdown,
  InfoTooltip,
  SettingContainer,
  SettingsGroup,
} from "@/components/ui";
import { ResetButton } from "../../ui/ResetButton";

import { ProviderSelect } from "../PostProcessingSettingsApi/ProviderSelect";
import { ProviderLocationBadge } from "../PostProcessingSettingsApi/ProviderLocationBadge";
import { WhereTextGoes } from "../PostProcessingSettingsApi/WhereTextGoes";
import { BaseUrlField } from "../PostProcessingSettingsApi/BaseUrlField";
import { ApiKeyField } from "../PostProcessingSettingsApi/ApiKeyField";
import { ModelSelect } from "../PostProcessingSettingsApi/ModelSelect";
import { LocalModelSelect } from "../PostProcessingSettingsApi/LocalModelSelect";
import { EffortSetting } from "../PostProcessingSettingsApi/EffortSetting";
import { usePostProcessProviderState } from "../PostProcessingSettingsApi/usePostProcessProviderState";
import { ShortcutInput } from "../ShortcutInput";
import { useSettings } from "../../../hooks/useSettings";
// DanyWhere: context from earlier dictations in the same window.
import { DictationContextSettings } from "../dictation-context/DictationContextSettings";
import { CollectedContextSettings } from "../collected-context/CollectedContextSettings";
// DanyWhere: one prompt library for all profiles.
import { PromptLibrary } from "./PromptLibrary";
// DanyWhere (strand E2): each profile value with its chain and the profiles
// that deviate from it. The provider's settings are shown as text under the
// defaults: their controls take the values of the page's scope as props.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";
import { useSettingsScope } from "../profiles/scope/SettingsScope";
// DanyWhere: setting it up with questions anyone can answer (sidecar qa
// 2026-11-26_2250, 4.5).
import { PostProcessSetup } from "./setup/PostProcessSetup";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";
import { providerName } from "@/lib/displayNames";
// DanyWhere (sidecar qa 2026-12-02_2350, V4): the mode at the top of the
// page and the time limit at its end, both on Advanced before.
import { PostProcessModeSetting } from "../PostProcessMode";
import { PostProcessTimeout } from "../PostProcessTimeouts";
import {
  LocalModelStateLine,
  useLocalModelShortState,
} from "./setup/LocalModelState";
import { LOCAL_PROVIDER_ID } from "@/lib/postProcessSetup/localModel";
import { postProcessReadiness } from "@/lib/postProcessSetup/readiness";
import {
  providerBesideServer,
  serverModelInUse,
} from "@/lib/postProcessSetup/serverModel";
import {
  ProviderBesideServerLine,
  ServerModelCard,
} from "./setup/ServerModelCard";
import { useLocalModel } from "@/stores/localModelStore";
import {
  CollapsibleGroup,
  DisclosureRow,
  useOpenByItself,
  useOwnHere,
} from "./Collapsible";

const PostProcessingSettingsApiComponent: React.FC = () => {
  const { t } = useTranslation();
  const state = usePostProcessProviderState();

  return (
    <>
      <ScopedSetting field="post_process_provider_id" textOnly>
        <SettingContainer
          title={t("settings.postProcessing.api.provider.title")}
          description={t("settings.postProcessing.api.provider.description")}
          descriptionMode="tooltip"
          layout="horizontal"
          grouped={true}
        >
          <div className="flex items-center gap-2">
            <ProviderSelect
              ariaLabel={t("settings.postProcessing.api.provider.title")}
              options={state.providerOptions}
              value={state.selectedProviderId}
              onChange={state.handleProviderSelect}
            />
            {/* DanyWhere: on this computer or in the cloud. */}
            <ProviderLocationBadge provider={state.selectedProvider} />
          </div>
        </SettingContainer>
      </ScopedSetting>
      {/* DanyWhere: whom the text goes to, and the country
          (`danywhere_core::words_go`). */}
      <div className="px-4 pb-2">
        <WhereTextGoes
          providerId={state.selectedProviderId}
          revision={state.selectedProvider?.base_url}
        />
      </div>

      {/* DanyWhere: what the model on this computer is doing (sidecar qa
          2026-12-04_0825), the one chosen here (qa 2026-12-04_1255). */}
      {state.selectedProviderId === LOCAL_PROVIDER_ID && (
        <div className="px-4 py-2">
          <LocalModelStateLine modelId={state.model} />
        </div>
      )}

      {state.isAppleProvider ? (
        state.appleIntelligenceUnavailable ? (
          <Alert variant="error" contained>
            {t("settings.postProcessing.api.appleIntelligence.unavailable")}
          </Alert>
        ) : null
      ) : (
        <>
          {state.isCustomProvider && (
            <ScopedSetting
              field="post_process_providers"
              entry={state.selectedProviderId}
              textOnly
            >
              <SettingContainer
                title={t("settings.postProcessing.api.apiFormat.title")}
                description={t(
                  "settings.postProcessing.api.apiFormat.description",
                )}
                descriptionMode="tooltip"
                layout="horizontal"
                grouped={true}
              >
                <Dropdown
                  ariaLabel={t("settings.postProcessing.api.apiFormat.title")}
                  options={[
                    {
                      value: "openai",
                      label: t(
                        "settings.postProcessing.api.apiFormat.options.openai",
                      ),
                    },
                    {
                      value: "anthropic",
                      label: t(
                        "settings.postProcessing.api.apiFormat.options.anthropic",
                      ),
                    },
                  ]}
                  selectedValue={state.apiFormat}
                  onSelect={(value) =>
                    state.handleApiFormatChange(value as PostProcessApiFormat)
                  }
                  disabled={state.isApiFormatUpdating}
                />
              </SettingContainer>
            </ScopedSetting>
          )}

          {state.selectedProvider?.id === "custom" && (
            <ScopedSetting
              field="post_process_providers"
              entry={state.selectedProviderId}
              textOnly
            >
              <SettingContainer
                title={t("settings.postProcessing.api.baseUrl.title")}
                description={t(
                  "settings.postProcessing.api.baseUrl.description",
                )}
                descriptionMode="tooltip"
                layout="horizontal"
                grouped={true}
              >
                <div className="flex items-center gap-2">
                  <BaseUrlField
                    value={state.baseUrl}
                    onBlur={state.handleBaseUrlChange}
                    placeholder={
                      state.apiFormat === "anthropic"
                        ? t(
                            "settings.postProcessing.api.baseUrl.placeholderAnthropic",
                          )
                        : t("settings.postProcessing.api.baseUrl.placeholder")
                    }
                    disabled={state.isBaseUrlUpdating}
                    className="min-w-[380px]"
                  />
                </div>
              </SettingContainer>
            </ScopedSetting>
          )}

          <ScopedSetting
            field="post_process_api_keys"
            entry={state.selectedProviderId}
            textOnly
          >
            <SettingContainer
              title={t("settings.postProcessing.api.apiKey.title")}
              description={t("settings.postProcessing.api.apiKey.description")}
              descriptionMode="tooltip"
              layout="horizontal"
              grouped={true}
            >
              <div className="flex items-center gap-2">
                <ApiKeyField
                  value={state.apiKey}
                  onBlur={state.handleApiKeyChange}
                  placeholder={t(
                    "settings.postProcessing.api.apiKey.placeholder",
                  )}
                  disabled={state.isApiKeyUpdating}
                  className="min-w-[320px]"
                />
              </div>
            </SettingContainer>
          </ScopedSetting>
        </>
      )}

      {!state.isAppleProvider && (
        <ScopedSetting
          field="post_process_models"
          entry={state.selectedProviderId}
          textOnly
        >
          <SettingContainer
            title={t("settings.postProcessing.api.model.title")}
            description={
              state.isCustomProvider
                ? t("settings.postProcessing.api.model.descriptionCustom")
                : t("settings.postProcessing.api.model.descriptionDefault")
            }
            descriptionMode="tooltip"
            layout="stacked"
            grouped={true}
          >
            {/* DanyWhere: the models on this computer by their names, with
                size and state (sidecar qa 2026-12-04_1255). */}
            {state.selectedProviderId === LOCAL_PROVIDER_ID ? (
              <LocalModelSelect
                ariaLabel={t("settings.postProcessing.api.model.title")}
                value={state.model}
                onSelect={state.handleModelSelect}
                disabled={state.isModelUpdating}
              />
            ) : (
              <div className="flex items-center gap-2">
                <ModelSelect
                  ariaLabel={t("settings.postProcessing.api.model.title")}
                  value={state.model}
                  options={state.modelOptions}
                  disabled={state.isModelUpdating}
                  isLoading={state.isFetchingModels}
                  placeholder={
                    state.modelOptions.length > 0
                      ? t(
                          "settings.postProcessing.api.model.placeholderWithOptions",
                        )
                      : t(
                          "settings.postProcessing.api.model.placeholderNoOptions",
                        )
                  }
                  onSelect={state.handleModelSelect}
                  onCreate={state.handleModelCreate}
                  onBlur={() => {}}
                  className="flex-1 min-w-[380px]"
                />
                <ResetButton
                  onClick={state.handleRefreshModels}
                  disabled={state.isFetchingModels}
                  ariaLabel={t(
                    "settings.postProcessing.api.model.refreshModels",
                  )}
                  className="flex h-10 w-10 items-center justify-center"
                >
                  <RefreshCcw
                    className={`h-4 w-4 ${state.isFetchingModels ? "animate-spin" : ""}`}
                  />
                </ResetButton>
              </div>
            )}
          </SettingContainer>
        </ScopedSetting>
      )}

      {/* DanyWhere: how much the model thinks, per profile. */}
      {!state.isAppleProvider && (
        <ScopedSetting
          field="post_process_efforts"
          entry={state.selectedProviderId}
          textOnly
        >
          <EffortSetting
            providerId={state.selectedProviderId}
            model={state.model}
          />
        </ScopedSetting>
      )}
    </>
  );
};

export const PostProcessingSettingsApi = React.memo(
  PostProcessingSettingsApiComponent,
);
PostProcessingSettingsApi.displayName = "PostProcessingSettingsApi";

// DanyWhere: the prompt library with the active profile's order, instead
// of Handy's one selected prompt.
export const PostProcessingSettingsPrompts = React.memo(PromptLibrary);
PostProcessingSettingsPrompts.displayName = "PostProcessingSettingsPrompts";

/** The profile values of the provider settings. */
const PROVIDER_FIELDS = [
  "post_process_provider_id",
  "post_process_providers",
  "post_process_api_keys",
  "post_process_models",
  "post_process_efforts",
] as const;

/** The provider of the page's scope as the page names it: its name, and
 * its model, the model on this computer by its name (sidecar qa
 * 2026-12-04_0825; the profile's own, qa 2026-12-04_1255). */
const useScopeProvider = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const id = getSetting("post_process_provider_id") ?? "";
  const provider = (getSetting("post_process_providers") ?? []).find(
    (candidate) => candidate.id === id,
  );
  const model = getSetting("post_process_models")?.[id] ?? "";
  const local = id === LOCAL_PROVIDER_ID;
  const localModel = useLocalModel(model);
  return {
    model,
    local,
    providerLabel: provider ? providerName(provider, t) : id,
    modelName: local ? (localModel?.name ?? model) : model,
  };
};

/** DanyWhere (sidecar qa 2026-12-02_2350, V4): a profile's provider
 * settings, folded with the provider and model beside them while the
 * profile follows the defaults', open where it has one of its own. */
const ProfileProvider: React.FC = () => {
  const { t } = useTranslation();
  const [open, toggle] = useOpenByItself(useOwnHere(PROVIDER_FIELDS));
  const { model, local, providerLabel, modelName } = useScopeProvider();
  // After the model on this computer comes what it is doing.
  const localState = useLocalModelShortState(local, model);
  const summary = [providerLabel, modelName, localState]
    .filter(Boolean)
    .join(" · ");
  return (
    <DisclosureRow
      label={t("settings.postProcessing.api.provider.title")}
      summary={summary}
      open={open}
      onToggle={toggle}
    >
      <PostProcessingSettingsApi />
    </DisclosureRow>
  );
};

/** DanyWhere (user, 2026-12-08, "93: a"): while a model of a DanyWhere
 * server's own post-processes (`serverModelInUse`), a profile's page names
 * the server above its provider, with the card of the defaults' page, since
 * that model post-processes this profile's dictations too. Under it, what
 * the profile's provider is for then ("92: a"), where it is ready
 * (`postProcessReadiness`): the provider by its name, the model on this
 * computer by its own. Nothing without such a model. */
const ProfileServer: React.FC = () => {
  const { settings } = useSettings();
  const { local, providerLabel, modelName } = useScopeProvider();
  const serverModel = serverModelInUse(settings);
  if (serverModel === null) return null;
  const role =
    postProcessReadiness(settings) === "ready"
      ? providerBesideServer(settings)
      : null;
  return (
    <div className="space-y-2 px-4 py-3">
      <ServerModelCard modelId={serverModel} />
      {role && (
        <ProviderBesideServerLine
          role={role}
          provider={local ? modelName : providerLabel}
        />
      )}
    </div>
  );
};

/** DanyWhere (sidecar qa 2026-12-02_2350, V4): the post-processing time
 * limit, folded at the end of the page with its value beside the title. */
const Limits: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const [open, toggle] = useOpenByItself(
    useOwnHere(["post_process_timeout_secs"]),
  );
  const seconds = getSetting("post_process_timeout_secs");
  return (
    <CollapsibleGroup
      title={t("settings.postProcessing.sections.limits")}
      summary={
        seconds != null
          ? `${seconds} ${t("settings.advanced.llmTimeouts.unit")}`
          : undefined
      }
      open={open}
      onToggle={toggle}
    >
      <ScopedSetting field="post_process_timeout_secs">
        <PostProcessTimeout descriptionMode="tooltip" grouped={true} />
      </ScopedSetting>
    </CollapsibleGroup>
  );
};

export const PostProcessingSettings: React.FC = () => {
  const { t } = useTranslation();
  // DanyWhere (strand E2): a deviating profile's prompts under the
  // defaults, as the names of its active ones (P7.2).
  const { settings, getSetting, setPostProcessProvider } = useSettings();
  const library = getSetting("post_process_prompts") ?? [];
  const promptSummary = (values: Record<string, unknown>) => {
    const order = Array.isArray(values.post_process_prompt_order)
      ? (values.post_process_prompt_order as PromptOrderEntry[])
      : [];
    const names = order
      .filter((entry) => entry.active)
      .map((entry) => library.find((p) => p.id === entry.id)?.name)
      .filter((name): name is string => Boolean(name));
    return names.length > 0
      ? t("settings.profileView.summary.active", { names: names.join(", ") })
      : t("settings.profileView.summary.noneActive");
  };

  // DanyWhere: the setup writes into the defaults, so it is on their page;
  // a profile's page shows its provider settings, folded while they follow
  // the defaults'. Under the defaults they wait under "All providers …" or
  // "Advanced".
  const scope = useSettingsScope();
  const inDefaults = scope?.kind === "defaults";
  const [providersOpen, setProvidersOpen] = useState(false);

  // DanyWhere (sidecar qa 2026-12-02_2350, V4): the page in the order
  // When, With What, Prompts, Context, Limits. With "Never" it stays, and
  // what follows "When" is dimmed but can still be changed.
  const never = getSetting("post_process_mode") === "never";

  // DanyWhere (user, 2026-12-08, "108: a"): while a model of a DanyWhere
  // server's own post-processes (`serverModelInUse`), the info behind
  // "When" names the server that post-processes where it named the provider
  // a dictation goes to, as the sentence under the buttons does
  // (`PostProcessModeSetting`).
  const whenInfo =
    serverModelInUse(settings) === null
      ? t("settings.postProcessing.mode.description")
      : t("settings.postProcessing.mode.serverDescription");

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t("settings.postProcessing.sections.when")}
        titleAction={<InfoTooltip text={whenInfo} />}
      >
        <ScopedSetting field="post_process_mode">
          <PostProcessModeSetting />
        </ScopedSetting>
      </SettingsGroup>

      <div
        data-dimmed={never ? "true" : "false"}
        className={`space-y-6 motion-safe:transition-opacity ${
          never ? "opacity-60 hover:opacity-100 focus-within:opacity-100" : ""
        }`}
      >
        <SettingsGroup
          title={t("settings.postProcessing.sections.withWhat")}
          titleAction={
            inDefaults ? (
              <ManualHelpButton
                page={MANUAL_PAGES.postProcessingSetup}
                chapter={t("manual.chapters.postProcessingSetup")}
              />
            ) : undefined
          }
        >
          {inDefaults ? (
            <PostProcessSetup
              place="settings"
              providersOpen={providersOpen}
              onToggleProviders={() => setProvidersOpen((open) => !open)}
              onOpenProviders={(providerId) => {
                setProvidersOpen(true);
                // As choosing it in the form below does (qa
                // 2026-11-26_2250, D, N9).
                if (providerId) void setPostProcessProvider(providerId);
              }}
            />
          ) : (
            <>
              <ProfileServer />
              <ProfileProvider />
            </>
          )}
          {inDefaults && providersOpen && <PostProcessingSettingsApi />}
        </SettingsGroup>

        <SettingsGroup
          title={t("settings.postProcessing.prompts.library.title")}
          titleAction={
            <>
              <InfoTooltip
                text={t("settings.postProcessing.prompts.library.description")}
              />
              {/* DanyWhere: the manual's chapter on prompts. */}
              <ManualHelpButton
                page={MANUAL_PAGES.prompts}
                chapter={t("manual.chapters.prompts")}
              />
            </>
          }
        >
          <ScopedSetting
            field="post_process_prompt_order"
            summary={promptSummary}
          >
            <PostProcessingSettingsPrompts />
          </ScopedSetting>
        </SettingsGroup>

        {/* DanyWhere: each of its values has its own wrapper. */}
        <SettingsGroup
          title={t("settings.postProcessing.context.title")}
          titleAction={
            <InfoTooltip text={t("settings.postProcessing.context.privacy")} />
          }
        >
          <DictationContextSettings />
        </SettingsGroup>

        {/* DanyWhere: the collected context, the app's and no profile's. */}
        <CollectedContextSettings />

        <Limits />
      </div>
    </div>
  );
};
