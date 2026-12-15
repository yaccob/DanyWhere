import { useCallback, useEffect, useMemo, useState } from "react";
import { enteredKey } from "@/lib/storedSecret";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../../hooks/useSettings";
import { providerName } from "@/lib/displayNames";
import {
  commands,
  type PostProcessApiFormat,
  type PostProcessProvider,
} from "@/bindings";
import { LOCAL_PROVIDER_ID } from "@/lib/postProcessSetup/localModel";
import {
  chosenLocalModel,
  localModelsInUse,
} from "@/lib/postProcessSetup/localModels";
import { useLocalModelStore } from "@/stores/localModelStore";
import { useSettingsStore } from "@/stores/settingsStore";
import type { ModelOption } from "./types";
import type { DropdownOption } from "../../ui/Dropdown";
import {
  forgetLoadedAttempt,
  modelFetchAttemptKey,
  modelsLoadedFor,
  shouldAutoFetchModels,
} from "./modelAutoFetch";

// Providers (with their key and base URL) whose model list this app session
// asked for without getting it yet, so a failing request is not repeated on
// every render (a loaded one is forgotten, see forgetLoadedAttempt).
const triedModelFetches = new Set<string>();

type PostProcessProviderState = {
  providerOptions: DropdownOption[];
  selectedProviderId: string;
  selectedProvider: PostProcessProvider | undefined;
  isCustomProvider: boolean;
  isAppleProvider: boolean;
  appleIntelligenceUnavailable: boolean;
  baseUrl: string;
  handleBaseUrlChange: (value: string) => void;
  isBaseUrlUpdating: boolean;
  apiFormat: PostProcessApiFormat;
  handleApiFormatChange: (value: PostProcessApiFormat) => void;
  isApiFormatUpdating: boolean;
  apiKey: string;
  handleApiKeyChange: (value: string) => void;
  isApiKeyUpdating: boolean;
  model: string;
  handleModelChange: (value: string) => void;
  modelOptions: ModelOption[];
  isModelUpdating: boolean;
  isFetchingModels: boolean;
  handleProviderSelect: (providerId: string) => void;
  handleModelSelect: (value: string) => void;
  handleModelCreate: (value: string) => void;
  handleRefreshModels: () => void;
};

const APPLE_PROVIDER_ID = "apple_intelligence";

export const usePostProcessProviderState = (): PostProcessProviderState => {
  const { t } = useTranslation();
  const {
    settings,
    isUpdating,
    setPostProcessProvider,
    updatePostProcessBaseUrl,
    updatePostProcessApiFormat,
    updatePostProcessApiKey,
    updatePostProcessModel,
    fetchPostProcessModels,
    postProcessModelOptions,
  } = useSettings();

  // Settings are guaranteed to have providers after migration
  const providers = settings?.post_process_providers || [];

  const selectedProviderId = useMemo(() => {
    return settings?.post_process_provider_id || providers[0]?.id || "openai";
  }, [providers, settings?.post_process_provider_id]);

  const selectedProvider = useMemo(() => {
    return (
      providers.find((provider) => provider.id === selectedProviderId) ||
      providers[0]
    );
  }, [providers, selectedProviderId]);

  const isAppleProvider = selectedProvider?.id === APPLE_PROVIDER_ID;
  const [appleIntelligenceUnavailable, setAppleIntelligenceUnavailable] =
    useState(false);

  // Use settings directly as single source of truth
  const baseUrl = selectedProvider?.base_url ?? "";
  const apiFormat = selectedProvider?.api_format ?? "openai";
  const apiKey = settings?.post_process_api_keys?.[selectedProviderId] ?? "";
  const model = settings?.post_process_models?.[selectedProviderId] ?? "";
  // DanyWhere: the model stored here for the provider `local`.
  const localModelHere =
    settings?.post_process_models?.[LOCAL_PROVIDER_ID] ?? "";

  const providerOptions = useMemo<DropdownOption[]>(() => {
    return providers.map((provider) => ({
      value: provider.id,
      label: providerName(provider, t),
    }));
  }, [providers, t]);

  const handleProviderSelect = useCallback(
    async (providerId: string) => {
      // Clear error state on any selection attempt (allows dismissing the error)
      setAppleIntelligenceUnavailable(false);

      if (providerId === selectedProviderId) return;

      // Check Apple Intelligence availability before selecting
      if (providerId === APPLE_PROVIDER_ID) {
        const available = await commands.checkAppleIntelligenceAvailable();
        if (!available) {
          setAppleIntelligenceUnavailable(true);
          // Don't return - still set the provider so dropdown shows the selection
          // The backend gracefully handles unavailable Apple Intelligence
        }
      }

      const stored = await setPostProcessProvider(providerId);

      // DanyWhere: choosing the model on this computer while it is missing
      // downloads it, its progress showing under the choice (sidecar qa
      // 2026-12-04_0825, decided); without room the place says why. It is
      // the model stored here for it, else the suggested one (qa
      // 2026-12-04_1255). Only once the choice is stored (review of
      // feat/more-local-models, finding 8).
      if (stored && providerId === LOCAL_PROVIDER_ID) {
        void useLocalModelStore
          .getState()
          .ensureDownloaded(localModelHere || undefined);
      }

      // DanyWhere: the effect below loads the new provider's models, as it
      // does whenever the page shows a provider whose list isn't loaded yet.
    },
    [selectedProviderId, setPostProcessProvider, localModelHere],
  );

  const handleBaseUrlChange = useCallback(
    (value: string) => {
      if (!selectedProvider || selectedProvider.id !== "custom") {
        return;
      }
      const trimmed = value.trim();
      if (trimmed && trimmed !== baseUrl) {
        void updatePostProcessBaseUrl(selectedProvider.id, trimmed);
      }
    },
    [selectedProvider, baseUrl, updatePostProcessBaseUrl],
  );

  const handleApiFormatChange = useCallback(
    (value: PostProcessApiFormat) => {
      if (value !== apiFormat) {
        void updatePostProcessApiFormat(selectedProviderId, value);
      }
    },
    [apiFormat, selectedProviderId, updatePostProcessApiFormat],
  );

  // A stored key is a mark here (`@/lib/storedSecret`); only what the
  // person typed is written.
  const handleApiKeyChange = useCallback(
    (value: string) => {
      const entered = enteredKey(apiKey, value);
      if (entered !== apiKey) {
        void updatePostProcessApiKey(selectedProviderId, entered);
      }
    },
    [apiKey, selectedProviderId, updatePostProcessApiKey],
  );

  const handleModelChange = useCallback(
    (value: string) => {
      const trimmed = value.trim();
      if (trimmed !== model) {
        void updatePostProcessModel(selectedProviderId, trimmed);
      }
    },
    [model, selectedProviderId, updatePostProcessModel],
  );

  const handleModelSelect = useCallback(
    async (value: string) => {
      const chosen = value.trim();
      const stored = await updatePostProcessModel(selectedProviderId, chosen);
      // DanyWhere: a model on this computer that isn't downloaded starts
      // its download at once, as choosing the provider does (sidecar qa
      // 2026-12-04_1255), once the choice is stored (review of
      // feat/more-local-models, finding 8).
      if (!stored || selectedProviderId !== LOCAL_PROVIDER_ID || !chosen) {
        return;
      }
      const localModels = useLocalModelStore.getState();
      // The download the choice before started by itself stops, unless
      // some place still uses its model (finding 2).
      const before = chosenLocalModel(localModels.models, localModelHere);
      if (before && before.model_id !== chosen) {
        await localModels.dropAutoDownload(
          before.model_id,
          localModelsInUse(
            useSettingsStore.getState().settings,
            localModels.models,
          ),
        );
      }
      await useLocalModelStore.getState().ensureDownloaded(chosen);
    },
    [selectedProviderId, updatePostProcessModel, localModelHere],
  );

  const handleModelCreate = useCallback(
    (value: string) => {
      void updatePostProcessModel(selectedProviderId, value);
    },
    [selectedProviderId, updatePostProcessModel],
  );

  const handleRefreshModels = useCallback(() => {
    if (isAppleProvider) return;
    void fetchPostProcessModels(selectedProviderId);
  }, [fetchPostProcessModels, isAppleProvider, selectedProviderId]);

  const availableModelsRaw = postProcessModelOptions[selectedProviderId] || [];

  const modelOptions = useMemo<ModelOption[]>(() => {
    const seen = new Set<string>();
    const options: ModelOption[] = [];

    const upsert = (value: string | null | undefined) => {
      const trimmed = value?.trim();
      if (!trimmed || seen.has(trimmed)) return;
      seen.add(trimmed);
      options.push({ value: trimmed, label: trimmed });
    };

    // Add available models from API
    for (const candidate of availableModelsRaw) {
      upsert(candidate);
    }

    // Ensure current model is in the list
    upsert(model);

    return options;
  }, [availableModelsRaw, model]);

  const isBaseUrlUpdating = isUpdating(
    `post_process_base_url:${selectedProviderId}`,
  );
  const isApiFormatUpdating = isUpdating(
    `post_process_api_format:${selectedProviderId}`,
  );
  const isApiKeyUpdating = isUpdating(
    `post_process_api_key:${selectedProviderId}`,
  );
  const isModelUpdating = isUpdating(
    `post_process_model:${selectedProviderId}`,
  );
  const isFetchingModels = isUpdating(
    `post_process_models_fetch:${selectedProviderId}`,
  );

  const isCustomProvider = selectedProvider?.id === "custom";

  // DanyWhere: load the model list when the page shows a provider that is set
  // up and whose list this app session hasn't loaded or tried yet, e.g. right
  // after the app starts, after switching providers, or once a key is entered.
  // Handy only loaded it on a provider switch or the refresh button, so after
  // every restart the dropdown held just the selected model.
  const modelsLoaded = modelsLoadedFor(
    postProcessModelOptions,
    selectedProviderId,
  );
  useEffect(() => {
    forgetLoadedAttempt(
      triedModelFetches,
      modelFetchAttemptKey(selectedProviderId, baseUrl, apiKey),
      modelsLoaded,
    );
  }, [selectedProviderId, baseUrl, apiKey, modelsLoaded]);
  useEffect(() => {
    const attempt = modelFetchAttemptKey(selectedProviderId, baseUrl, apiKey);
    if (
      !shouldAutoFetchModels({
        providerId: selectedProviderId,
        baseUrl,
        apiKey,
        modelsLoaded,
        isFetching: isFetchingModels,
        alreadyTried: triedModelFetches.has(attempt),
      })
    ) {
      return;
    }
    triedModelFetches.add(attempt);
    void fetchPostProcessModels(selectedProviderId);
  }, [
    selectedProviderId,
    baseUrl,
    apiKey,
    modelsLoaded,
    isFetchingModels,
    fetchPostProcessModels,
  ]);

  return {
    providerOptions,
    selectedProviderId,
    selectedProvider,
    isCustomProvider,
    isAppleProvider,
    appleIntelligenceUnavailable,
    baseUrl,
    handleBaseUrlChange,
    isBaseUrlUpdating,
    apiFormat,
    handleApiFormatChange,
    isApiFormatUpdating,
    apiKey,
    handleApiKeyChange,
    isApiKeyUpdating,
    model,
    handleModelChange,
    modelOptions,
    isModelUpdating,
    isFetchingModels,
    handleProviderSelect,
    handleModelSelect,
    handleModelCreate,
    handleRefreshModels,
  };
};
