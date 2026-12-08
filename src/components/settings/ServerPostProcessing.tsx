import React, { useCallback, useEffect, useId, useMemo, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  commands,
  type ServerFallback,
  type ServerPostProcessing as Setting,
  type ServerState,
} from "@/bindings";
import { providerName } from "@/lib/displayNames";
import { localModelName } from "@/lib/postProcessSetup/localModels";
import { useLocalModelList } from "@/stores/localModelStore";
import { Dropdown, type DropdownOption } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";

interface ServerPostProcessingProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again what the server offers. */
  recheckMs?: number;
}

const TEXTS = "settings.advanced.serverPostProcessing";

// The first choice's values, as the menu holds them: one per kind, a model
// of the server's with its id after the prefix.
const HERE = "off";
const FORWARD = "forward";
const MODEL = "model:";

const valueOf = (setting: Setting): string =>
  setting.kind === "model" ? `${MODEL}${setting.id}` : setting.kind;

const settingOf = (value: string): Setting => {
  if (value === FORWARD) return { kind: "forward" };
  if (value.startsWith(MODEL)) {
    return { kind: "model", id: value.slice(MODEL.length) };
  }
  return { kind: "off" };
};

/** The second choice's values with the keys of their texts. */
const FALLBACKS: ReadonlyArray<[ServerFallback, string]> = [
  ["keep_text", "keepText"],
  ["profile_provider", "profileProvider"],
];

/** Sentences one after the other: a space between them, none after an
 * ideographic full stop (as the row "DanyWhere Server" puts its own). */
const inARow = (sentences: string[]): string =>
  sentences.reduce(
    (text, next) =>
      text === "" ? next : `${text}${text.endsWith("。") ? "" : " "}${next}`,
    "",
  );

/**
 * The line under the title for what the backend says of the server: that
 * none is set, that no session is open, or what the server post-processes
 * with and whom it hands on to; and, while a server is set, what the choice
 * sends over the net. A model of the server's keeps the dictation from every
 * other provider only while the text as dictated is the way back, so the
 * sentence that says so is left out otherwise.
 */
const lineFor = (
  state: ServerState,
  setting: Setting,
  fallback: ServerFallback,
  nameOfModel: (id: string) => string,
  nameOfProvider: (id: string) => string,
  t: TFunction,
): string => {
  if (state.status === "off") return t(`${TEXTS}.noServer`);
  const sentences: string[] = [];
  if (state.status !== "connected") {
    sentences.push(t(`${TEXTS}.noSession`));
  } else {
    if (state.post_process_models.length > 0) {
      sentences.push(
        t(`${TEXTS}.offersModels`, {
          models: state.post_process_models.map(nameOfModel).join(", "),
        }),
      );
    }
    if (state.post_process_forwards.length > 0) {
      sentences.push(
        t(`${TEXTS}.offersForwards`, {
          providers: state.post_process_forwards.map(nameOfProvider).join(", "),
        }),
      );
    }
    if (sentences.length === 0) sentences.push(t(`${TEXTS}.offersNothing`));
  }
  if (setting.kind === "model" && fallback === "keep_text") {
    sentences.push(t(`${TEXTS}.modelNote`));
  }
  if (setting.kind === "forward") sentences.push(t(`${TEXTS}.forwardNote`));
  return inARow(sentences);
};

/** DanyWhere: the settings `server_post_processing` and
 * `server_post_processing_fallback`, the application's, right after the row
 * "DanyWhere Server". While a DanyWhere server is set, the first says who
 * post-processes a dictation (`danywhere_core::post_process_place`): each
 * profile's provider from this computer, as it comes; a model of the
 * server's own, for every profile; or the profile's provider, asked by the
 * server with the profile's key. The second says what follows when the
 * server was to and didn't: the text as it was dictated, as it comes, or the
 * profile's provider from this computer, with a warning.
 *
 * What the server offers comes and goes with the link to it and no event
 * tells, so the row asks when it opens, after every save, and again and
 * again while it shows. What is stored stays chosen whatever the server
 * offers: a choice the server doesn't offer right now says so in its name
 * and never changes by itself. */
export const ServerPostProcessing: React.FC<ServerPostProcessingProps> =
  React.memo(
    ({ descriptionMode = "tooltip", grouped = false, recheckMs = 2000 }) => {
      const { t } = useTranslation();
      const whoId = useId();
      const fallbackId = useId();
      const { getSetting, updateSetting, isUpdating } = useSettings();
      const setting: Setting = getSetting("server_post_processing") ?? {
        kind: "off",
      };
      const fallback: ServerFallback =
        getSetting("server_post_processing_fallback") ?? "keep_text";
      const providers = getSetting("post_process_providers");
      const [state, setState] = useState<ServerState | null>(null);
      const [asked, setAsked] = useState(0);
      const askAgain = useCallback(() => setAsked((count) => count + 1), []);

      useEffect(() => {
        let current = true;
        let again: ReturnType<typeof setTimeout> | undefined;
        const later = () => {
          again = setTimeout(askAgain, recheckMs);
        };
        commands
          .getServerState()
          .then((now) => {
            if (!current) return;
            setState(now);
            later();
          })
          .catch(() => {
            if (!current) return;
            // Without an answer the row shows its choices and no line.
            setState(null);
            later();
          });
        return () => {
          current = false;
          clearTimeout(again);
        };
      }, [asked, recheckMs, askAgain]);

      const offeredModels = state?.post_process_models;
      const forwards = (state?.post_process_forwards.length ?? 0) > 0;
      const storedModel = setting.kind === "model" ? setting.id : null;
      // The server names its own models by ids; the app has a name for
      // those it could run itself.
      const localModels = useLocalModelList(
        storedModel !== null || (offeredModels?.length ?? 0) > 0,
      );
      const nameOfModel = useCallback(
        (id: string) => localModelName(localModels, id),
        [localModels],
      );
      // A provider the app doesn't have goes by the server's id.
      const nameOfProvider = useCallback(
        (id: string) => {
          const known = providers?.find((provider) => provider.id === id);
          return known ? providerName(known, t) : id;
        },
        [providers, t],
      );

      const whoOptions = useMemo<DropdownOption[]>(() => {
        const options: DropdownOption[] = [
          { value: HERE, label: t(`${TEXTS}.who.off`) },
        ];
        for (const id of offeredModels ?? []) {
          options.push({
            value: `${MODEL}${id}`,
            label: t(`${TEXTS}.who.model`, { model: nameOfModel(id) }),
          });
        }
        // What is stored stays in the list. Before the backend's first
        // answer nobody knows what the server offers, so it reads as it is.
        if (storedModel !== null && !offeredModels?.includes(storedModel)) {
          options.push({
            value: `${MODEL}${storedModel}`,
            label: t(
              offeredModels
                ? `${TEXTS}.who.modelNotOffered`
                : `${TEXTS}.who.model`,
              { model: nameOfModel(storedModel) },
            ),
          });
        }
        if (forwards) {
          options.push({ value: FORWARD, label: t(`${TEXTS}.who.forward`) });
        } else if (setting.kind === "forward") {
          options.push({
            value: FORWARD,
            label: t(
              state ? `${TEXTS}.who.forwardNotOffered` : `${TEXTS}.who.forward`,
            ),
          });
        }
        return options;
      }, [
        t,
        state,
        offeredModels,
        forwards,
        storedModel,
        setting.kind,
        nameOfModel,
      ]);

      const fallbackOptions = useMemo<DropdownOption[]>(
        () =>
          FALLBACKS.map(([value, key]) => ({
            value,
            label: t(`${TEXTS}.fallback.${key}`),
          })),
        [t],
      );

      const line = state
        ? lineFor(state, setting, fallback, nameOfModel, nameOfProvider, t)
        : null;
      // The way back is the server's: without one in use there is none.
      const here = setting.kind === "off";

      return (
        <SettingContainer
          title={t(`${TEXTS}.title`)}
          description={t(`${TEXTS}.description`)}
          descriptionMode={descriptionMode}
          grouped={grouped}
          layout="stacked"
        >
          {line && <p className="mb-2 text-sm">{line}</p>}
          <div className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-2 gap-y-1">
            <span id={whoId} className="text-xs text-ink-3">
              {t(`${TEXTS}.who.label`)}
            </span>
            <div role="group" aria-labelledby={whoId}>
              <Dropdown
                options={whoOptions}
                selectedValue={valueOf(setting)}
                onSelect={async (value) => {
                  if (value === valueOf(setting)) return;
                  await updateSetting(
                    "server_post_processing",
                    settingOf(value),
                  );
                  askAgain();
                }}
                disabled={isUpdating("server_post_processing")}
              />
            </div>
            <span
              id={fallbackId}
              className={`text-xs text-ink-3 ${here ? "opacity-50" : ""}`}
            >
              {t(`${TEXTS}.fallback.label`)}
            </span>
            <div role="group" aria-labelledby={fallbackId}>
              <Dropdown
                options={fallbackOptions}
                selectedValue={fallback}
                onSelect={async (value) => {
                  const next = FALLBACKS.find(([known]) => known === value);
                  if (!next || next[0] === fallback) return;
                  await updateSetting(
                    "server_post_processing_fallback",
                    next[0],
                  );
                  askAgain();
                }}
                disabled={here || isUpdating("server_post_processing_fallback")}
              />
            </div>
          </div>
        </SettingContainer>
      );
    },
  );
