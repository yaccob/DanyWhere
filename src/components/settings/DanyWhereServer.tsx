import React, { useCallback, useEffect, useId, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { catalog } from "@handy-computer/models";
import {
  commands,
  type ModelInfo,
  type ServerState,
  type ServerStatus,
} from "@/bindings";
import { repoIdOf } from "@/lib/models/retired";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { Input } from "../ui/Input";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";

interface DanyWhereServerProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  /** How often the row asks again where the link to the server stands. */
  recheckMs?: number;
}

const TEXTS = "settings.advanced.danywhereServer";

/** Where the link stands without a session, as the text key of its state. */
const STATUS_TEXT: Record<
  Exclude<ServerStatus, "off" | "connected">,
  string
> = {
  connecting: `${TEXTS}.connecting`,
  unreachable: `${TEXTS}.unreachable`,
  unknown_key: `${TEXTS}.unknownKey`,
  too_many_sessions: `${TEXTS}.tooManySessions`,
  other_version: `${TEXTS}.otherVersion`,
  invalid_address: `${TEXTS}.invalidAddress`,
  not_a_server: `${TEXTS}.notAServer`,
};

/** The catalog's models by their ids, which is how a server names its own. */
const CATALOG_BY_ID = new Map(
  catalog.models.map((model) => [model.id, model] as const),
);

/**
 * The name of the model a server calls `catalogId`: the app's name for it
 * (its list holds the models as "<repository>/<file>", so the catalog's
 * repository finds it), else the catalog's, else, for a model no catalog
 * here knows, the server's id as it is.
 */
const nameOf = (
  catalogId: string,
  listed: ModelInfo[],
  t: TFunction,
): string => {
  const known = CATALOG_BY_ID.get(catalogId);
  if (!known) return catalogId;
  const own = listed.find(
    (model) => !model.is_custom && repoIdOf(model) === known.repository,
  );
  return own ? getTranslatedModelName(own, t) : known.name;
};

/** Sentences one after the other: a space between them, none after an
 * ideographic full stop. */
const inARow = (sentences: string[]): string =>
  sentences.reduce(
    (text, next) =>
      text === "" ? next : `${text}${text.endsWith("。") ? "" : " "}${next}`,
    "",
  );

/**
 * The line under the title for what the backend says of the link: nothing
 * while no server is set, one sentence per state without a session, and
 * with one the server's name and build and what it offers.
 */
const lineFor = (
  state: ServerState,
  listed: ModelInfo[],
  t: TFunction,
): string | null => {
  if (state.status === "off") return null;
  if (state.status !== "connected") return t(STATUS_TEXT[state.status]);
  // A session has a name and a build; without them there is nothing to say.
  if (state.server === null || state.version === null) return null;
  const offers: string[] = [];
  if (state.live_models.length > 0) offers.push(t(`${TEXTS}.offersPreview`));
  if (state.text_models.length > 0) {
    offers.push(
      t(`${TEXTS}.offersText`, {
        models: state.text_models.map((id) => nameOf(id, listed, t)).join(", "),
      }),
    );
  }
  if (offers.length === 0) offers.push(t(`${TEXTS}.offersNothing`));
  return inARow([
    t(`${TEXTS}.connected`, { server: state.server, version: state.version }),
    ...offers,
  ]);
};

interface ServerFieldProps {
  settingKey: "server_address" | "server_access_key";
  label: string;
  type: "text" | "password";
  placeholder?: string;
  /** The backend has answered a new value. */
  onStored: () => void;
}

/** One of the row's two fields: stored when the field is left or Enter is
 * pressed, without the spaces around it, and only when it changed. */
const ServerField: React.FC<ServerFieldProps> = ({
  settingKey,
  label,
  type,
  placeholder,
  onStored,
}) => {
  const id = useId();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const stored = getSetting(settingKey) ?? "";
  const [draft, setDraft] = useState(stored);

  // Follow changes from elsewhere (another window, a refused save).
  useEffect(() => setDraft(stored), [stored]);

  const commit = async () => {
    const next = draft.trim();
    setDraft(next);
    if (next === stored) return;
    await updateSetting(settingKey, next);
    onStored();
  };

  return (
    <>
      <label htmlFor={id} className="text-xs text-ink-3">
        {label}
      </label>
      <Input
        id={id}
        type={type}
        variant="compact"
        className="w-64"
        value={draft}
        placeholder={placeholder}
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        autoComplete="off"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        disabled={isUpdating(settingKey)}
      />
    </>
  );
};

/** DanyWhere: the settings `server_address` and `server_access_key`, the
 * application's, among the experimental settings of the Debug page. A
 * DanyWhere server is another computer that transcribes instead of this one
 * and shows the words while the user dictates, with the speech models it
 * offers (`danywhere_core::speech_server`); with no address, as it comes,
 * there is none, and nothing changes. The link to the server comes and goes
 * by itself and no event tells, so the row asks where it stands when it
 * opens, after every save, and again and again while it shows. */
export const DanyWhereServer: React.FC<DanyWhereServerProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false, recheckMs = 2000 }) => {
    const { t } = useTranslation();
    const [state, setState] = useState<ServerState | null>(null);
    const [asked, setAsked] = useState(0);
    const listed = useModelStore((store) => store.models);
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
          // Without an answer the row shows its description.
          setState(null);
          later();
        });
      return () => {
        current = false;
        clearTimeout(again);
      };
    }, [asked, recheckMs, askAgain]);

    const line = state ? lineFor(state, listed, t) : null;

    return (
      <SettingContainer
        title={t(`${TEXTS}.title`)}
        description={line || t(`${TEXTS}.description`)}
        // Where the link stands is said in the row: a tooltip would hide it.
        descriptionMode={line ? "inline" : descriptionMode}
        grouped={grouped}
      >
        <div className="grid grid-cols-[auto_auto] items-center gap-x-2 gap-y-1 ps-4">
          <ServerField
            settingKey="server_address"
            label={t(`${TEXTS}.address`)}
            type="text"
            placeholder={t(`${TEXTS}.addressPlaceholder`)}
            onStored={askAgain}
          />
          <ServerField
            settingKey="server_access_key"
            label={t(`${TEXTS}.accessKey`)}
            type="password"
            onStored={askAgain}
          />
        </div>
      </SettingContainer>
    );
  },
);
