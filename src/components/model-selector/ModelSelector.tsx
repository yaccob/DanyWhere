import { forHere, modelOf, onlyHere } from "@/lib/modelChoice";
import { askServer } from "@/hooks/useOfferedModels";
import React, { useState, useRef, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { commands, events } from "@/bindings";
import { getTranslatedModelName } from "../../lib/utils/modelTranslation";
import { useModelStore } from "../../stores/modelStore";
import { LANGUAGE_DETECTOR_ID } from "../../hooks/useLanguageDetector";
import {
  areModelsLocked,
  useModelsLocked,
} from "../../stores/transcriptionJobsStore";
import ModelStatusButton from "./ModelStatusButton";
import ModelDropdown from "./ModelDropdown";
import DownloadProgressDisplay from "./DownloadProgressDisplay";

type ModelStatus =
  | "ready"
  | "loading"
  | "downloading"
  | "verifying"
  | "error"
  | "unloaded"
  | "none";

interface ModelSelectorProps {
  onError?: (error: string) => void;
}

const ModelSelector: React.FC<ModelSelectorProps> = ({ onError }) => {
  const { t } = useTranslation();
  const {
    models,
    currentModel,
    downloadProgress,
    verifyingModels,
    selectModel,
  } = useModelStore();
  const modelsLocked = useModelsLocked();

  const [modelStatus, setModelStatus] = useState<ModelStatus>("unloaded");
  const [modelError, setModelError] = useState<string | null>(null);
  const [showModelDropdown, setShowModelDropdown] = useState(false);
  // Track pending model switch for optimistic display
  const [pendingModelId, setPendingModelId] = useState<string | null>(null);

  const dropdownRef = useRef<HTMLDivElement>(null);

  const displayModelId = pendingModelId || currentModel;

  // Check model status when currentModel changes
  useEffect(() => {
    const checkStatus = async () => {
      if (currentModel) {
        try {
          const statusResult = await commands.getTranscriptionModelStatus();
          if (statusResult.status === "ok") {
            setModelStatus(
              statusResult.data === currentModel ? "ready" : "unloaded",
            );
          }
        } catch {
          setModelStatus("error");
          setModelError("Failed to check model status");
        }
      } else {
        setModelStatus("none");
      }
    };
    checkStatus();
  }, [currentModel]);

  useEffect(() => {
    // Listen for model loading lifecycle events
    const modelStateUnlisten = events.modelStateChanged.listen((event) => {
      const { event_type, error } = event.payload;
      switch (event_type) {
        case "loading_started":
          setModelStatus("loading");
          setModelError(null);
          break;
        case "loading_completed":
          setModelStatus("ready");
          setModelError(null);
          setPendingModelId(null);
          break;
        case "loading_failed":
          setModelStatus("error");
          setModelError(error || "Failed to load model");
          setPendingModelId(null);
          break;
        case "unloaded":
          setModelStatus("unloaded");
          setModelError(null);
          break;
      }
    });

    // Auto-select model when download completes
    const downloadCompleteUnlisten = events.modelDownloadComplete.listen(
      (event) => {
        const modelId = event.payload;
        // The language detector downloads like a model but isn't one.
        if (modelId === LANGUAGE_DETECTOR_ID) return;
        setTimeout(async () => {
          try {
            const isRecording = await commands.isRecording();
            // A file job holds the current model until it's done.
            if (!isRecording && !areModelsLocked()) {
              // DanyWhere: a download changes no place (680 a): the chosen
              // model stays chosen where it was, whoever has the server's
              // line keeps it, whether the server answers now or not, and a
              // model it offers came along for when it doesn't.
              const { currentModel: chosen, models } = useModelStore.getState();
              if (modelOf(chosen) === modelId) return;
              const server = await askServer();
              if (server?.models?.includes(modelId)) return;
              if (server && chosen && !onlyHere(chosen, models)) return;
              const choice = forHere(
                models.find((m) => m.id === modelId) ?? { id: modelId },
              );
              setPendingModelId(choice);
              setModelError(null);
              setShowModelDropdown(false);
              const success = await selectModel(choice);
              if (!success) {
                setPendingModelId(null);
              }
            }
          } catch {
            // Ignore errors in auto-select
          }
        }, 500);
      },
    );

    // Click outside to close dropdown
    const handleClickOutside = (event: MouseEvent) => {
      if (
        dropdownRef.current &&
        !dropdownRef.current.contains(event.target as Node)
      ) {
        setShowModelDropdown(false);
      }
    };

    document.addEventListener("mousedown", handleClickOutside);

    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
      modelStateUnlisten.then((fn) => fn());
      downloadCompleteUnlisten.then((fn) => fn());
    };
  }, [selectModel]);

  const handleModelSelect = async (modelId: string) => {
    setPendingModelId(modelId);
    setModelError(null);
    setShowModelDropdown(false);
    const success = await selectModel(modelId);
    if (!success) {
      setPendingModelId(null);
      setModelStatus("error");
      setModelError("Failed to switch model");
      onError?.("Failed to switch model");
    }
  };

  const getModelDisplayText = (): string => {
    const verifyingKeys = Object.keys(verifyingModels);
    if (verifyingKeys.length > 0) {
      if (verifyingKeys.length === 1) {
        const modelId = verifyingKeys[0];
        const model = models.find((m) => m.id === modelId);
        const modelName = model
          ? getTranslatedModelName(model, t)
          : t("modelSelector.verifyingGeneric").replace("...", "");
        return t("modelSelector.verifying", { modelName });
      } else {
        return t("modelSelector.verifyingGeneric");
      }
    }

    const progressValues = Object.values(downloadProgress);
    if (progressValues.length > 0) {
      if (progressValues.length === 1) {
        const progress = progressValues[0];
        const percentage = Math.max(
          0,
          Math.min(100, Math.round(progress.percentage)),
        );
        return t("modelSelector.downloading", { percentage });
      } else {
        return t("modelSelector.downloadingMultiple", {
          count: progressValues.length,
        });
      }
    }

    const currentModelInfo = models.find(
      (m) => m.id === modelOf(displayModelId),
    );

    switch (modelStatus) {
      case "ready":
        return currentModelInfo
          ? getTranslatedModelName(currentModelInfo, t)
          : t("modelSelector.modelReady");
      case "loading":
        return currentModelInfo
          ? t("modelSelector.loading", {
              modelName: getTranslatedModelName(currentModelInfo, t),
            })
          : t("modelSelector.loadingGeneric");
      case "error":
        return modelError || t("modelSelector.modelError");
      case "unloaded":
        return currentModelInfo
          ? getTranslatedModelName(currentModelInfo, t)
          : t("modelSelector.modelUnloaded");
      case "none":
        return t("modelSelector.noModelDownloadRequired");
      default:
        return currentModelInfo
          ? getTranslatedModelName(currentModelInfo, t)
          : t("modelSelector.modelUnloaded");
    }
  };

  // Derive display status from model status + store state
  const getDisplayStatus = (): ModelStatus => {
    if (Object.keys(verifyingModels).length > 0) return "verifying";
    if (Object.keys(downloadProgress).length > 0) return "downloading";
    return modelStatus;
  };

  return (
    <>
      {/* Model Status and Switcher */}
      {/* 7 rem of the name with its dot and arrow in any window but one
          narrowed by larger text, and the room that is left (`Footer`). */}
      <div
        className="relative min-w-0 max-w-max shrink-0 grow basis-38 max-[639px]:shrink"
        ref={dropdownRef}
      >
        <ModelStatusButton
          status={getDisplayStatus()}
          displayText={getModelDisplayText()}
          isDropdownOpen={showModelDropdown}
          busy={modelsLocked}
          onClick={() => setShowModelDropdown(!showModelDropdown)}
        />

        {/* Model Dropdown */}
        {showModelDropdown && (
          <ModelDropdown
            models={models}
            currentModelId={displayModelId}
            locked={modelsLocked}
            onModelSelect={handleModelSelect}
          />
        )}
      </div>

      {/* Download Progress Bar for Models */}
      <DownloadProgressDisplay downloadProgress={downloadProgress} />
    </>
  );
};

export default ModelSelector;
