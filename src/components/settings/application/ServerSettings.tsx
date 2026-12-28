import { modelOf } from "@/lib/modelChoice";
import React, { useCallback, useEffect, useId, useState } from "react";
import { SERVER_LOOK_MS } from "@/lib/serverLook";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Check, Eye, EyeOff, Info, Laptop, Server } from "lucide-react";
import { catalog } from "@handy-computer/models";
import {
  commands,
  events,
  type DictationPlace,
  type HistoryEntry,
  type ModelInfo,
  type ServerKind,
  type ServerModel,
  type ServerModelPlace,
  type ServerNeeded,
  type ServerSignInState,
  type ServerState,
  type ServerStatus,
} from "@/bindings";
import { MANUAL_PAGES } from "@/lib/manual";
import { reasonSentence } from "@/lib/serverNeeded";
import { useDictationPlace } from "@/hooks/useDictationPlace";
import { repoIdOf } from "@/lib/models/retired";
import { addressIsSecret } from "@/lib/ownSelection";
import { isOpenToTheNetwork } from "@/lib/serverAddress";
import { enteredKey, isStoredMark } from "@/lib/storedSecret";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { notify } from "@/stores/noticeStore";
import { formatDateTime } from "@/utils/dateFormat";
import { useDraft } from "@/hooks/useDraft";
import { useProfiles } from "@/hooks/useProfiles";
import { useSettings } from "../../../hooks/useSettings";
import {
  computePlace,
  transcriptStep,
  type ComputePlace,
} from "../history/computePlace";
import { timeOfDay } from "../history/historyDays";
import { stepLine } from "../history/stepLine";
import { modelName } from "../history/versions";
import { ServerPostProcessing, type ServerUse } from "../ServerPostProcessing";
import { SharplightAccess } from "./ServerSignIn";
import { Alert } from "../../ui/Alert";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

interface ServerSettingsProps {
  /** How often the page asks again where the link to the server stands. */
  recheckMs?: number;
}

// The texts keep the key they had as a row of the Debug page (up to 0.9.5).
const TEXTS = "settings.advanced.danywhereServer";

/** The states without a session that a dictation's notice, the tray's and
 * the footer's line name too: the page says the same sentence
 * (`ServerState::reason`, `lib/serverNeeded.ts`), and, should the backend
 * name no reason, the one each state has as it comes. */
const SAID_AS_REASON: Partial<Record<ServerStatus, ServerNeeded>> = {
  unreachable: "unreachable",
  unknown_key: "key_refused",
  busy: "busy",
};

/** Where the link stands without a session in the states only this page
 * says, as the text key of its state. */
const STATUS_TEXT: Record<
  Exclude<
    ServerStatus,
    "off" | "connected" | "unreachable" | "unknown_key" | "busy"
  >,
  string
> = {
  connecting: `${TEXTS}.connecting`,
  too_many_sessions: `${TEXTS}.tooManySessions`,
  other_version: `${TEXTS}.otherVersion`,
  invalid_address: `${TEXTS}.invalidAddress`,
  not_a_server: `${TEXTS}.notAServer`,
};

/** Where the words for a Sharplight server differ from a DanyWhere
 * server's: its address is a base address over HTTP, and something that
 * answers there is no Sharplight server. */
const SHARPLIGHT_STATUS_TEXT: Partial<Record<ServerStatus, string>> = {
  invalid_address: `${TEXTS}.sharplight.invalidAddress`,
  not_a_server: `${TEXTS}.sharplight.notAServer`,
};

/** The kinds of server, in the order the choice lists them, with the text
 * key of each one's name. */
const KINDS: ReadonlyArray<[ServerKind, string]> = [
  ["danywhere", `${TEXTS}.kind.danywhere`],
  ["sharplight", `${TEXTS}.kind.sharplight`],
];

/** Each kind's own settings: a DanyWhere server's address and access key,
 * a Sharplight server's base address. A Sharplight server's key is no
 * setting: it lies in the sign-ins' file beside the sign-in
 * (`SharplightAccess`). */
const FIELDS = {
  danywhere: { address: "server_address", key: "server_access_key" },
  sharplight: { address: "sharplight_address", key: null },
} as const;

/** Who transcribes with a model, as the text key of its sentence. */
const PLACE_TEXT: Record<ServerModelPlace, string> = {
  server: `${TEXTS}.models.server`,
  no_session: `${TEXTS}.models.noSession`,
  not_offered: `${TEXTS}.models.notOffered`,
  not_asked: `${TEXTS}.models.notAsked`,
  chosen_here: `${TEXTS}.models.chosenHere`,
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
const nameOfOffered = (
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

/** Whether the app dictates with the catalog's `catalogId` now: the app
 * knows it as "<repository>/<file>" (`catalog::app_model_id`). */
const isInUse = (catalogId: string, current: string): boolean => {
  const known = CATALOG_BY_ID.get(catalogId);
  return !!known && current.startsWith(`${known.repository}/`);
};

/** The name of the model the app knows as `id`; the id itself for one its
 * list no longer has, so that the row still says which one is meant. */
const nameOfChosen = (
  id: string,
  listed: ModelInfo[],
  t: TFunction,
): string => {
  const own = listed.find((model) => model.id === modelOf(id));
  return own ? getTranslatedModelName(own, t) : modelOf(id);
};

/** What the state line says and what its dot shows. */
interface StateLine {
  kind: "connected" | "connecting" | "down" | "off";
  text: string;
}

/**
 * What a Sharplight server's refusal of the app (401, `unknown_key`) is
 * about, by what the app asks it with (finding 3 of the sidecar's
 * qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md:
 * signed out, the page said that the server doesn't know the access key,
 * although none was stored): a stored key, which keeps the sentence it
 * had; nobody signed in and no key; a sign-in whose own line already says
 * why (`problem`), which leaves the state line out; or a sign-in refused
 * for no reason it knows. `undefined` while the sign-in hasn't been read
 * yet, which says nothing for a moment rather than something wrong; `null`
 * when it can't be read, which keeps the key's sentence.
 */
const sharplightRefusal = (
  signIn: ServerSignInState | null | undefined,
): "key" | "signed_out" | "said_above" | "sign_in" | "wait" => {
  if (signIn === undefined) return "wait";
  if (signIn === null || signIn.key_stored) return "key";
  if (signIn.account === null) return "signed_out";
  return signIn.problem ? "said_above" : "sign_in";
};

/** The reason of a state without one from the backend: a Sharplight
 * server's refusal by the sign-in (`sharplightRefusal`), any other as it
 * comes (`SAID_AS_REASON`). */
const reasonAsItComes = (
  status: ServerStatus,
  kind: ServerKind,
  signIn?: ServerSignInState | null,
): ServerNeeded | undefined => {
  if (status !== "unknown_key" || kind !== "sharplight") {
    return SAID_AS_REASON[status];
  }
  switch (sharplightRefusal(signIn)) {
    case "signed_out":
      return "not_signed_in";
    case "sign_in":
      return "not_unlocked";
    default:
      return "key_refused";
  }
};

/** What becomes of a dictation meanwhile, by where it would go now (the
 * footer's line): this computer transcribes, or it waits in History. */
const meanwhileText = (place: DictationPlace | null): string | null => {
  switch (place?.kind) {
    case "local_server_down":
      return `${TEXTS}.meanwhileLocal`;
    case "waits_in_history":
      return `${TEXTS}.meanwhileHistory`;
    default:
      return null;
  }
};

/**
 * The line for what the backend says of the link: none while no server is
 * set, "off" while one is stored and the switch is off, one sentence per
 * state without a session, and with one the server's name and build. A
 * Sharplight server has no session and names no build: connected, the line
 * names its host. Signed out, not let in, a refused key, a busy server or
 * one not reached say the sentence a dictation's notice says for it
 * (`state.reason`), and what becomes of a dictation meanwhile (`place`);
 * so does a server whose model list answers while it refused the
 * dictation's last piece (`state.reason` while connected). A
 * Sharplight server that refuses the app says nothing here while the
 * sign-in's own line says why (`signIn`, see `sharplightRefusal`).
 */
const stateLineFor = (
  state: ServerState | null,
  stored: { enabled: boolean; address: string; kind: ServerKind },
  t: TFunction,
  signIn?: ServerSignInState | null,
  place: DictationPlace | null = null,
): StateLine | null => {
  if (state === null) return null;
  if (state.status === "off") {
    return !stored.enabled && stored.address !== ""
      ? { kind: "off", text: t(`${TEXTS}.off`) }
      : null;
  }
  if (state.status === "unknown_key" && stored.kind === "sharplight") {
    const refusal = sharplightRefusal(signIn);
    if (refusal === "wait" || refusal === "said_above") return null;
  }
  const saidAsReason = (reason: ServerNeeded): StateLine => {
    const meanwhile = meanwhileText(place);
    const sentence = reasonSentence(t, reason);
    return {
      kind: "down",
      text: meanwhile
        ? `${sentence}${sentence.endsWith("。") ? "" : " "}${t(meanwhile)}`
        : sentence,
    };
  };
  // Connected, and the server refused the dictation's last piece all the
  // same (busy, a page in between, a token refused): why, as the notice
  // says it, while the link keeps it.
  if (state.status === "connected" && state.reason) {
    return saidAsReason(state.reason);
  }
  if (state.status !== "connected") {
    const reason =
      state.reason ?? reasonAsItComes(state.status, stored.kind, signIn);
    if (reason && state.status in SAID_AS_REASON) {
      return saidAsReason(reason);
    }
    const status = state.status as keyof typeof STATUS_TEXT;
    const text =
      (stored.kind === "sharplight"
        ? SHARPLIGHT_STATUS_TEXT[status]
        : undefined) ?? STATUS_TEXT[status];
    return {
      kind: state.status === "connecting" ? "connecting" : "down",
      text: t(text),
    };
  }
  if (stored.kind === "sharplight") {
    if (state.server === null) return null;
    return {
      kind: "connected",
      text: t(`${TEXTS}.sharplight.connected`, { server: state.server }),
    };
  }
  // A session has a name and a build; without them there is nothing to say.
  if (state.server === null || state.version === null) return null;
  return {
    kind: "connected",
    text: t(`${TEXTS}.connected`, {
      server: state.server,
      version: state.version,
    }),
  };
};

const DOT: Record<StateLine["kind"], string> = {
  connected: "bg-moss",
  connecting: "bg-ink-3 animate-pulse",
  down: "bg-error",
  off: "bg-ink-3",
};

interface ServerFieldProps {
  settingKey: "server_address" | "server_access_key" | "sharplight_address";
  label: string;
  /** The access key: unreadable until its eye is clicked. */
  secret?: boolean;
  placeholder?: string;
  /** The backend has answered a new value. */
  onStored: () => void;
}

/** One of the page's two fields, of the kind of server chosen: stored when
 * the field is left or Enter is pressed, without the spaces around it, and
 * only when it changed. An address and a key read left to right in every
 * language. */
const ServerField: React.FC<ServerFieldProps> = ({
  settingKey,
  label,
  secret = false,
  placeholder,
  onStored,
}) => {
  const id = useId();
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  // A stored key is a mark here (`@/lib/storedSecret`): the window never
  // holds the key but while its eye shows it.
  const stored = getSetting(settingKey) ?? "";
  const { draft, type, put } = useDraft(stored);
  const [shown, setShown] = useState(false);
  const [revealed, setRevealed] = useState<string | null>(null);

  // The field follows changes from elsewhere (another window, a refused
  // save). A key that was shown is forgotten, and one being typed too: what
  // is typed after a mark counts only with that mark (`enteredKey`).
  useEffect(() => {
    if (secret) put(stored);
    setRevealed(null);
    setShown(false);
  }, [stored, secret, put]);

  const commit = async () => {
    const next = enteredKey(stored, draft);
    if (next === stored || (revealed !== null && next === revealed)) {
      put(revealed ?? stored);
      return;
    }
    put(next);
    await updateSetting(settingKey, next);
    onStored();
  };

  /** The eye: a stored key is asked for when it is shown, and forgotten
   * when it is hidden. */
  const toggleShown = async () => {
    if (shown) {
      setShown(false);
      if (revealed !== null && draft === revealed) put(stored);
      setRevealed(null);
      return;
    }
    if (secret && isStoredMark(stored) && draft === stored) {
      const key = await commands.getServerAccessKey();
      setRevealed(key);
      put(key);
    }
    setShown(true);
  };

  const ShownIcon = shown ? EyeOff : Eye;
  return (
    <>
      <label htmlFor={id} className="text-xs text-ink-3">
        {label}
      </label>
      <Input
        data-saves-on-blur
        data-setting-row={label}
        data-secret={secret || addressIsSecret(draft) || undefined}
        id={id}
        type={secret && !shown ? "password" : "text"}
        variant="compact"
        className="w-full min-w-0"
        dir="ltr"
        value={draft}
        placeholder={placeholder}
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        autoComplete="off"
        onChange={(event) => type(event.target.value)}
        onFocus={(event) => {
          // A stored key's mark: typing replaces it.
          if (isStoredMark(draft)) event.currentTarget.select();
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        disabled={isUpdating(settingKey)}
      />
      {secret ? (
        <button
          type="button"
          className="rounded p-1 text-ink-3 hover:text-ink-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
          aria-label={t(
            shown ? `${TEXTS}.hideAccessKey` : `${TEXTS}.showAccessKey`,
          )}
          onClick={() => void toggleShown()}
        >
          <ShownIcon className="size-4" aria-hidden="true" />
        </button>
      ) : (
        <span aria-hidden="true" />
      )}
    </>
  );
};

/** A group of the page whose rows are sentences, not settings. */
const ListGroup: React.FC<{ title: string; children: React.ReactNode }> = ({
  title,
  children,
}) => (
  <div data-server-group>
    <SettingsGroup title={title}>
      <ul className="px-4 py-3 space-y-2 text-sm">{children}</ul>
    </SettingsGroup>
  </div>
);

/** One sentence of such a group, behind the sign of what it says. */
const ListRow: React.FC<{
  icon: React.ElementType;
  tone?: string;
  /** The row of the last dictation: where its text was computed. */
  lastDictation?: string;
  children: React.ReactNode;
}> = ({ icon: Icon, tone = "text-ink-3", lastDictation, children }) => (
  <li className="flex items-start gap-2" data-last-dictation={lastDictation}>
    <Icon className={`size-4 shrink-0 mt-0.5 ${tone}`} aria-hidden="true" />
    <span className="min-w-0">{children}</span>
  </li>
);

/** The sign of the last dictation's row, by where its text was computed;
 * "none" for a dictation made without a server in use. */
const PLACE_SIGN: Record<
  ComputePlace | "none",
  { icon: React.ElementType; tone: string }
> = {
  server: { icon: Server, tone: "text-moss" },
  here_instead: { icon: Laptop, tone: "text-warning" },
  here: { icon: Laptop, tone: "text-ink-3" },
  none: { icon: Laptop, tone: "text-ink-3" },
};

/** DanyWhere: "Last Dictation", the page's answer to "did my last dictation
 * go to the server?": where the newest dictation's text was computed, in the
 * sentence History shows for it (`stepLine`), so both say it in the same
 * words. It asks History for its newest entry when it opens and whenever
 * History changes; without a dictation there is no group. */
const LastDictation: React.FC = () => {
  const { t, i18n } = useTranslation();
  const listed = useModelStore((store) => store.models);
  const [entry, setEntry] = useState<HistoryEntry | null>(null);
  const [asked, setAsked] = useState(0);

  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getHistoryEntries(null, 1))
      .then((result) => {
        if (!current) return;
        setEntry(
          result.status === "ok" ? (result.data.entries[0] ?? null) : null,
        );
      })
      .catch(() => {
        // Without an answer from History the page shows the rest.
        if (current) setEntry(null);
      });
    return () => {
      current = false;
    };
  }, [asked]);

  useEffect(() => {
    const listening = events.historyUpdatePayload.listen(() =>
      setAsked((count) => count + 1),
    );
    return () => {
      void listening.then((stop) => stop());
    };
  }, []);

  const made = entry ? transcriptStep(entry) : null;
  if (!entry || !made) return null;
  const place = computePlace(made.step.server) ?? "none";
  const { icon, tone } = PLACE_SIGN[place];
  // The time of day for a dictation of today, else its date too: the page
  // has no day's heading as History has.
  const today = new Date().toDateString();
  const time = (seconds: number): string =>
    new Date(seconds * 1000).toDateString() === today
      ? timeOfDay(seconds, i18n.language)
      : formatDateTime(String(seconds), i18n.language);
  return (
    <ListGroup title={t(`${TEXTS}.lastTitle`)}>
      <ListRow icon={icon} tone={tone} lastDictation={place}>
        {stepLine(entry, made.index, 0, {
          t,
          speechModel: (id) =>
            modelName(id, listed, (model) => getTranslatedModelName(model, t)),
          time,
        })}
      </ListRow>
      {place === "none" && (
        <ListRow icon={Info}>{t(`${TEXTS}.lastNoServer`)}</ListRow>
      )}
    </ListGroup>
  );
};

/** DanyWhere: Application settings › Server (sidecar qa 2026-12-08_1220),
 * the settings `server_enabled`, `server_kind`, `server_address` and
 * `server_access_key`, and `sharplight_address`.
 * A DanyWhere server is another computer that transcribes instead of this
 * one and shows the words while the user dictates, with the speech models
 * it offers (`danywhere_core::speech_server`); with no address, as it comes,
 * or with the switch off there is none, and nothing changes. The page says
 * where the link stands, what the server offers, and for every speech model
 * the settings chose who transcribes with it now. The link comes and goes
 * by itself and no event tells, so the page asks when it opens, after every
 * save, and again and again while it shows.
 *
 * Between what the server offers and the speech models stands the group
 * "Post-Processing on the Server" (`ServerPostProcessing`, the settings
 * `server_post_processing` and `server_post_processing_fallback`). It needs
 * the same answer, so the page hands it over instead of the group asking a
 * second time, and the group's saves make the page ask at once like the
 * page's own. The group stands there with a server in use and without
 * one.
 *
 * A Sharplight server is the second kind of server (`server_kind`,
 * `danywhere_core::sharplight_server`; sidecar qa 2026-12-10_2336): the
 * page shows the address and the key of the kind chosen, each kind keeps
 * its own, and the backend answers for the link of that kind. Into a
 * Sharplight server DanyWhere signs in through the browser where the server
 * offers it, or takes a key pasted from its console; both outside the
 * settings (`SharplightAccess`, sidecar qa 2026-12-11_0131). It writes
 * the text and shows the words as a DanyWhere server does, word lists and
 * "Translate" go along with Whisper only, and it post-processes as a
 * DanyWhere server with models of its own does, with the models its list
 * offers for that; it hands nothing on to a provider. */
export const ServerSettings: React.FC<ServerSettingsProps> = ({
  recheckMs = SERVER_LOOK_MS,
}) => {
  const { t, i18n } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const { profiles, displayName, defaultName } = useProfiles();
  const listed = useModelStore((store) => store.models);
  const currentModel = useModelStore((store) => store.currentModel);
  const [state, setState] = useState<ServerState | null>(null);
  // DanyWhere: the sign-in to a Sharplight server as its block last read it
  // (`SharplightAccess`); `undefined` until then. The state line weighs it.
  // What becomes of a dictation meanwhile, as the footer says it.
  const place = useDictationPlace();
  const [signIn, setSignIn] = useState<ServerSignInState | null | undefined>(
    undefined,
  );
  const [chosen, setChosen] = useState<ServerModel[]>([]);
  const [asked, setAsked] = useState(0);
  const askAgain = useCallback(() => setAsked((count) => count + 1), []);

  const kindId = useId();
  const enabled = getSetting("server_enabled") ?? true;
  const kind: ServerKind = getSetting("server_kind") ?? "danywhere";
  const sharplight = kind === "sharplight";
  const fields = FIELDS[kind];
  const address = (getSetting(fields.address) ?? "").trim();
  // The core's rules (`speech_server::server_in_use`,
  // `sharplight_server::sharplight_in_use`): the server of the kind chosen
  // is in use with its own address and the switch on, and either kind
  // post-processes alike (`post_process_place::server_set`). Read from the
  // settings, so it holds the moment they change.
  const server: ServerUse =
    address === "" ? "none" : enabled ? "in_use" : "off";
  // The texts that differ by the kind of server.
  const own = (name: string) =>
    sharplight ? `${TEXTS}.sharplight.${name}` : `${TEXTS}.${name}`;

  useEffect(() => {
    let current = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    const later = () => {
      again = setTimeout(askAgain, recheckMs);
    };
    Promise.resolve()
      .then(() => {
        // Closed before it came to asking: a page that is gone asks nothing.
        if (!current) return null;
        return Promise.all([
          commands.getServerState(),
          commands.getServerModels(),
        ]);
      })
      .then((answers) => {
        if (!current || !answers) return;
        const [now, models] = answers;
        setState(now);
        setChosen(models);
        later();
      })
      .catch(() => {
        if (!current) return;
        // Without an answer the page shows its fields and nothing else.
        setState(null);
        setChosen([]);
        later();
      });
    return () => {
      current = false;
      clearTimeout(again);
    };
  }, [asked, recheckMs, askAgain]);

  /** Dictates with the server's model `catalogId`; a failure is said. */
  const dictateWith = async (catalogId: string) => {
    const result = await commands.useServerModel(catalogId);
    if (result.status === "error") {
      notify({
        cause: "person",
        title: t("onboarding.server.modelNotChosen"),
        detail: result.error,
      });
      return;
    }
    useModelStore.getState().setCurrentModel(result.data);
    askAgain();
  };

  const setEnabled = async (next: boolean) => {
    await updateSetting("server_enabled", next);
    askAgain();
  };

  const kindOptions: DropdownOption[] = KINDS.map(([value, text]) => ({
    value,
    label: t(text),
  }));
  const setKind = async (value: string) => {
    const next = KINDS.find(([option]) => option === value)?.[0];
    if (!next || next === kind) return;
    await updateSetting("server_kind", next);
    askAgain();
  };

  /** "A, B, and C" as the language in use says it. */
  const listOf = (items: string[]): string =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(items);

  const line = stateLineFor(
    state,
    { enabled, address, kind },
    t,
    signIn,
    place,
  );
  const session = line?.kind === "connected" ? state : null;
  /** The server's models this app can dictate with: a DanyWhere server may
   * offer one no catalog here knows. */
  const dictateWithModels = (session?.text_models ?? []).filter(
    (id) => sharplight || CATALOG_BY_ID.has(id),
  );

  /** Who chose a model: the defaults and the profiles, by their names. A
   * profile that is gone meanwhile is left out. */
  const chosenBy = (model: ServerModel): string[] => [
    ...(model.defaults ? [defaultName] : []),
    ...model.profiles.flatMap((id) => {
      const profile = profiles.find((known) => known.id === id);
      return profile
        ? [t(`${TEXTS}.models.profile`, { name: displayName(profile) })]
        : [];
    }),
  ];
  const models = chosen
    .map((model) => ({ model, by: chosenBy(model) }))
    .filter(({ by }) => by.length > 0);

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup
        title={t(own("title"))}
        description={t(own("about"))}
        // DanyWhere (user, 2026-12-08, "126: a"): the manual's chapter on a
        // DanyWhere server, a click away from the page that sets one up.
        titleAction={
          <ManualHelpButton
            page={MANUAL_PAGES.danywhereServer}
            chapter={t("manual.chapters.danywhereServer")}
          />
        }
        // Where a server comes from: one sentence, here alone.
        note={<p className="text-xs text-ink-3 mt-1">{t(own("whereFrom"))}</p>}
      >
        <ToggleSwitch
          checked={enabled}
          onChange={setEnabled}
          isUpdating={isUpdating("server_enabled")}
          label={t(`${TEXTS}.use.label`)}
          description={t(`${TEXTS}.use.description`)}
          descriptionMode="tooltip"
          grouped={true}
        />
        <div className="px-4 py-3 grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2">
          <span id={kindId} className="text-xs text-ink-3">
            {t(`${TEXTS}.kind.label`)}
          </span>
          <div
            data-setting-row={t(`${TEXTS}.kind.label`)}
            role="group"
            aria-labelledby={kindId}
            className="min-w-0"
          >
            <Dropdown
              ariaLabelledBy={kindId}
              options={kindOptions}
              selectedValue={kind}
              onSelect={setKind}
              disabled={isUpdating("server_kind")}
            />
          </div>
          <span aria-hidden="true" />
          {/* Each kind's own fields: a field of the other kind never
              takes over what was typed into this one. */}
          <ServerField
            key={fields.address}
            settingKey={fields.address}
            label={t(`${TEXTS}.address`)}
            placeholder={t(own("addressPlaceholder"))}
            onStored={askAgain}
          />
          {fields.key === null ? (
            <SharplightAccess
              asked={asked}
              onChanged={askAgain}
              onState={setSignIn}
            />
          ) : (
            <ServerField
              key={fields.key}
              settingKey={fields.key}
              label={t(`${TEXTS}.accessKey`)}
              secret={true}
              onStored={askAgain}
            />
          )}
        </div>
        {line && (
          <p
            data-server-state={line.kind}
            className="px-4 py-3 flex items-start gap-2 text-sm"
          >
            <span
              aria-hidden="true"
              className={`mt-1.5 size-2 shrink-0 rounded-full ${DOT[line.kind]}`}
            />
            <span className="min-w-0">{line.text}</span>
          </p>
        )}
        {enabled && isOpenToTheNetwork(address, kind) && (
          <Alert variant="warning" contained={true}>
            {t(own("unencrypted"))}
          </Alert>
        )}
      </SettingsGroup>

      {session && (
        <ListGroup title={t(`${TEXTS}.offersTitle`)}>
          {session.live_models.length > 0 && (
            <ListRow icon={Check} tone="text-moss">
              {t(`${TEXTS}.offersPreview`)}
            </ListRow>
          )}
          {session.text_models.length > 0 && (
            <ListRow icon={Check} tone="text-moss">
              {t(`${TEXTS}.offersText`, {
                models: listOf(
                  session.text_models.map((id) => nameOfOffered(id, listed, t)),
                ),
              })}
            </ListRow>
          )}
          {session.live_models.length === 0 &&
            session.text_models.length === 0 && (
              <ListRow icon={Info}>{t(`${TEXTS}.offersNothing`)}</ListRow>
            )}
          {session.text_models.length > 0 && (
            <ListRow icon={Info}>
              {t(
                sharplight
                  ? `${TEXTS}.sharplight.withWhisperOnly`
                  : `${TEXTS}.notThroughServer`,
                {
                  translate: t("settings.advanced.translateToEnglish.label"),
                },
              )}
            </ListRow>
          )}
        </ListGroup>
      )}

      {/* DanyWhere: the server's speech models to dictate with, so that a
          person has a way to them besides the onboarding (finding 5 b of
          the sidecar's qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md);
          the app also chooses one for the person's languages by itself
          (`server_model_choice`). With a DanyWhere server it is the way to
          the server's model for a person who chose theirs for this computer
          before the server was there: that choice stays until they take
          another. */}
      {session && dictateWithModels.length > 0 && (
        <ListGroup title={t(`${TEXTS}.sharplight.dictateWith`)}>
          {dictateWithModels.map((id) => {
            const inUse = isInUse(id, currentModel);
            return (
              <ListRow
                key={id}
                icon={inUse ? Check : Server}
                tone={inUse ? "text-moss" : "text-ink-3"}
              >
                <button
                  type="button"
                  aria-pressed={inUse}
                  disabled={inUse}
                  onClick={() => void dictateWith(id)}
                  className={
                    inUse
                      ? "text-left"
                      : "text-left underline underline-offset-2 hover:text-ink-1"
                  }
                >
                  {nameOfOffered(id, listed, t)}
                </button>
                {inUse && <> {t(`${TEXTS}.sharplight.inUse`)}</>}
              </ListRow>
            );
          })}
        </ListGroup>
      )}

      {/* Always there, unlike the offer above it: without a server in use
          it shows what is stored, locked, and without an address it says
          that no server is set, since the state line above says nothing
          then. */}
      <ServerPostProcessing state={state} server={server} onStored={askAgain} />

      {models.length > 0 && (
        <ListGroup title={t(`${TEXTS}.modelsTitle`)}>
          {models.map(({ model, by }) => (
            <ListRow
              key={model.model}
              icon={model.place === "server" ? Server : Laptop}
              tone={
                model.place === "server"
                  ? "text-moss"
                  : model.place === "no_session"
                    ? "text-warning"
                    : "text-ink-3"
              }
            >
              {t(PLACE_TEXT[model.place], {
                model: nameOfChosen(model.model, listed, t),
                chosenBy: listOf(by),
              })}
            </ListRow>
          ))}
        </ListGroup>
      )}

      {/* Only where a server is stored: without one the question never
          comes up. */}
      {address !== "" && <LastDictation />}
    </div>
  );
};
