import React, { useCallback, useEffect, useId, useMemo, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  commands,
  type ServerFallback,
  type ServerHands,
  type ServerPostProcessing as Setting,
  type ServerState,
  type TextTo,
} from "@/bindings";
import {
  inARow,
  nameCheckSentence,
  serverSentences,
} from "@/lib/whereTextGoes";
import { providerInSentence, providerName } from "@/lib/displayNames";
import { serverModelName } from "@/lib/postProcessSetup/serverModel";
import { useLocalModelList } from "@/stores/localModelStore";
import { Dropdown, type DropdownOption } from "../ui/Dropdown";
import { InfoTooltip } from "../ui/InfoTooltip";
import { SettingsGroup } from "../ui/SettingsGroup";
import { useSettings } from "../../hooks/useSettings";
import { useAskedScope } from "../../hooks/useAskedScope";

/** What the settings say of the server of the kind chosen (`server_kind`;
 * `danywhere_core::speech_server::server_in_use` for a DanyWhere server,
 * `danywhere_core::sharplight_server::sharplight_in_use` for a Sharplight
 * server): one is in use (its address is stored and the switch "Use
 * Server" is on), one is stored and switched off, or none is stored (no
 * address, whatever the switch says). Either kind post-processes alike
 * (`danywhere_core::post_process_place::server_set`). */
export type ServerUse = "in_use" | "off" | "none";

interface ServerPostProcessingProps {
  /** What the backend said of the link to the server when the page asked
   * last; null before its first answer and without one. */
  state: ServerState | null;
  /** What the settings say of a server, which holds the moment they
   * change. */
  server: ServerUse;
  /** A choice was stored: the page asks the backend at once what holds
   * now, instead of at its next turn. */
  onStored: () => void;
}

// The texts keep the key they had as a row of the Debug page.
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

/**
 * The line above the choices for what the backend says of a server in use:
 * that no link to it stands (a DanyWhere server's session, a Sharplight
 * server's answer to its model list), or what the server post-processes
 * with and whom it hands on to (a Sharplight server hands on to nobody);
 * and what the choice sends over the net. A model of the
 * server's keeps the dictation from every other provider only while the
 * text as dictated is the way back, so the sentence that says so is left
 * out otherwise. `whom`: the sentences on whom the server passes the text
 * to and whom this computer sends it to when it didn't
 * (`danywhere_core::words_go`), in place of the general note on handing
 * on where they name the provider.
 */
const lineFor = (
  state: ServerState,
  setting: Setting,
  fallback: ServerFallback,
  nameOfModel: (id: string) => string,
  nameOfProvider: (id: string) => string,
  whom: string[],
  t: TFunction,
): string => {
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
          providers: state.post_process_forwards
            .map((id) => providerInSentence(nameOfProvider(id), t))
            .join(", "),
        }),
      );
    }
    if (sentences.length === 0) sentences.push(t(`${TEXTS}.offersNothing`));
  }
  if (setting.kind === "model" && fallback === "keep_text") {
    sentences.push(t(`${TEXTS}.modelNote`));
  }
  if (setting.kind === "forward" && whom.length === 0) {
    sentences.push(t(`${TEXTS}.forwardNote`));
  }
  sentences.push(...whom);
  return inARow(sentences);
};

/** DanyWhere: the settings `server_post_processing` and
 * `server_post_processing_fallback`, the application's, as a group of the
 * page Server (`application/ServerSettings.tsx`), after what the server
 * offers and before the speech models; a row of the Debug page until
 * 2026-12-08. While a server is in use, a DanyWhere server or a Sharplight
 * server, the first says who post-processes a dictation
 * (`danywhere_core::post_process_place`): each profile's provider from this
 * computer, as it comes; a model of the server's own, for every profile; or
 * the profile's provider, asked by the server with the profile's key, where
 * the server hands on (a Sharplight server doesn't). The second says what
 * follows when the server was to and didn't: the text as it was dictated,
 * as it comes, or the profile's provider from this computer, with a
 * warning.
 *
 * What the server offers comes and goes with the link to it. The page asks
 * the backend where the link stands, again and again while it shows, and
 * hands the group what it said (`state`); the group asks nothing itself,
 * and has the page ask at once after every save (`onStored`). What is stored
 * stays chosen whatever the server offers: a choice the server doesn't
 * offer right now says so in its name and never changes by itself.
 *
 * Without a server in use (`server`: no address, or the switch "Use Server"
 * off) the group stays, both choices locked, and what is stored reads as it
 * is stored: no server is asked, so nothing says what one offers. While no
 * address is stored the group says that no server is set, whatever the
 * switch says: the page says nothing of a link then. With an address stored
 * and the switch off it says nothing: a server is set, and the page says
 * right above that it is off (the user's decisions of 2026-12-08). */
export const ServerPostProcessing: React.FC<ServerPostProcessingProps> =
  React.memo(({ state, server, onStored }) => {
    const { t, i18n } = useTranslation();
    const inUse = server === "in_use";
    const whoId = useId();
    const fallbackId = useId();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const setting: Setting = getSetting("server_post_processing") ?? {
      kind: "off",
    };
    const fallback: ServerFallback =
      getSetting("server_post_processing_fallback") ?? "keep_text";
    const providers = getSetting("post_process_providers");
    // Whom the server passes the text to, by what is stored
    // (`danywhere_core::words_go::server_post_processing`): asked again
    // whenever the answer can have changed: any stored setting (the
    // address, the kind, a sign-in, the profile in use, the provider) and
    // the link to the server (its state on this page, and the place of a
    // dictation, `useAskedScope`).
    const [hands, setHands] = useState<ServerHands | null>(null);
    // Whether the check of the word lists' names goes through the server
    // (`get_name_check_server`), asked with the same choices.
    const [nameCheck, setNameCheck] = useState<TextTo | null>(null);
    // Whether handing on, chosen over an encrypted connection, is off since
    // the server's address has none
    // (`danywhere_core::server_post_process_choice::forward_held_back`),
    // asked with the same choices.
    const [heldBack, setHeldBack] = useState(false);
    const { settings: stored, placeChanged } = useAskedScope();
    const link = `${state?.status ?? ""}|${state?.server ?? ""}|${(
      state?.post_process_models ?? []
    ).join(",")}|${(state?.post_process_forwards ?? []).join(",")}`;
    useEffect(() => {
      let current = true;
      Promise.resolve()
        .then(() =>
          Promise.all([
            commands.getServerTextHands(),
            commands.getNameCheckServer(null),
            commands.getForwardHeldBack(),
          ]),
        )
        .then(([answer, check, held]) => {
          if (current) {
            setHands(answer ?? null);
            setNameCheck(check ?? null);
            setHeldBack(held === true);
          }
        })
        .catch(() => {});
      return () => {
        current = false;
      };
    }, [stored, placeChanged, server, link]);

    // What a server offers is known of a server in use alone, and only
    // once the backend answered for it: the settings say at once that one
    // is in use, the backend's answer follows the page's next question.
    const known =
      inUse && state !== null && state.status !== "off" ? state : null;
    const offeredModels = known?.post_process_models;
    const forwards = (known?.post_process_forwards.length ?? 0) > 0;
    const storedModel = setting.kind === "model" ? setting.id : null;
    // The server names its own models by ids; the app has a name for
    // those it could run itself and for DanyWhere's server's own.
    const localModels = useLocalModelList(
      storedModel !== null || (offeredModels?.length ?? 0) > 0,
    );
    const nameOfModel = useCallback(
      (id: string) => serverModelName(localModels, id),
      [localModels],
    );
    // A provider the app doesn't have goes by the server's id.
    const nameOfProvider = useCallback(
      (id: string) => {
        const found = providers?.find((provider) => provider.id === id);
        return found ? providerName(found, t) : id;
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
      // What is stored stays in the list. While nobody knows what the
      // server offers, it reads as it is.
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
            known ? `${TEXTS}.who.forwardNotOffered` : `${TEXTS}.who.forward`,
          ),
        });
      }
      return options;
    }, [
      t,
      known,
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

    // Without an address no server is set, and the page says nothing else
    // of one: the group says it, where the server's offer stands otherwise.
    const checkSentence = inUse
      ? nameCheckSentence(nameCheck, t, i18n.language)
      : null;
    const whom = [
      ...(inUse && hands ? serverSentences(hands, t, i18n.language) : []),
      ...(checkSentence ? [checkSentence] : []),
      ...(inUse && heldBack ? [t(`${TEXTS}.forwardHeldBack`)] : []),
    ];
    const line =
      server === "none"
        ? t(`${TEXTS}.noServer`)
        : known
          ? lineFor(
              known,
              setting,
              fallback,
              nameOfModel,
              nameOfProvider,
              whom,
              t,
            )
          : whom.length > 0
            ? inARow(whom)
            : null;
    // Without a server in use neither choice decides anything.
    const locked = !inUse;
    // The way back is the server's: without one that post-processes there
    // is none.
    const here = setting.kind === "off";

    return (
      <SettingsGroup
        title={t(`${TEXTS}.title`)}
        titleAction={<InfoTooltip text={t(`${TEXTS}.description`)} />}
      >
        <div className="px-4 py-3">
          {line && <p className="mb-2 text-sm">{line}</p>}
          <div className="grid grid-cols-[auto_minmax(0,1fr)] narrow:grid-cols-[minmax(0,1fr)] items-center gap-x-2 gap-y-1">
            <span
              id={whoId}
              className={`text-xs text-ink-3 ${locked ? "opacity-50" : ""}`}
            >
              {t(`${TEXTS}.who.label`)}
            </span>
            <div
              data-setting-row={t(`${TEXTS}.who.label`)}
              role="group"
              aria-labelledby={whoId}
            >
              <Dropdown
                ariaLabelledBy={whoId}
                options={whoOptions}
                selectedValue={valueOf(setting)}
                onSelect={async (value) => {
                  if (value === valueOf(setting)) return;
                  await updateSetting(
                    "server_post_processing",
                    settingOf(value),
                  );
                  onStored();
                }}
                disabled={locked || isUpdating("server_post_processing")}
              />
            </div>
            <span
              id={fallbackId}
              className={`text-xs text-ink-3 ${
                locked || here ? "opacity-50" : ""
              }`}
            >
              {t(`${TEXTS}.fallback.label`)}
            </span>
            <div
              data-setting-row={t(`${TEXTS}.fallback.label`)}
              role="group"
              aria-labelledby={fallbackId}
            >
              <Dropdown
                ariaLabelledBy={fallbackId}
                options={fallbackOptions}
                selectedValue={fallback}
                onSelect={async (value) => {
                  const next = FALLBACKS.find(([option]) => option === value);
                  if (!next || next[0] === fallback) return;
                  await updateSetting(
                    "server_post_processing_fallback",
                    next[0],
                  );
                  onStored();
                }}
                disabled={
                  locked ||
                  here ||
                  isUpdating("server_post_processing_fallback")
                }
              />
            </div>
          </div>
        </div>
      </SettingsGroup>
    );
  });
