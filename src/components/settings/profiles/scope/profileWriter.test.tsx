// DanyWhere: no value of the defaults or a profile gets lost on its way to
// the backend. Answers come late or in another order, and reads of the
// settings that began earlier come in between: the last value given stays,
// on screen and in what is stored, and a change right after another one
// builds on it; a value the backend refuses goes back alone, with one
// notice; and each lands in the profile whose page it was given on, also
// when another one is in use by the time it is stored.
import { describe, expect, test } from "bun:test";
import { act, renderHook } from "@testing-library/react";
import type { AppSettings } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import {
  DEFAULTS_SCOPE,
  scopeValues,
  type LayeredSettings,
  type Scope,
} from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { writeValue } from "./profileWriter";
import { SettingsScopeProvider } from "./SettingsScope";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const work: Scope = { kind: "profile", id: WORK };
const home: Scope = { kind: "profile", id: HOME };

const VOLUME = "audio_feedback_volume";
const LANGUAGES = "spoken_languages";
const ENTRIES = "context_max_entries";
const PROVIDERS = "post_process_providers";

const CUSTOM = {
  id: "custom",
  label: "Custom",
  base_url: "http://127.0.0.1:1111/v1",
  api_format: "openai",
};

const START = settingsWith({
  defaults: {
    [VOLUME]: 1,
    [LANGUAGES]: ["de"],
    [ENTRIES]: 3,
    [PROVIDERS]: [CUSTOM],
  },
  profiles: [
    { id: WORK, name: "Work" },
    { id: HOME, name: "Home" },
  ],
  activeProfileId: WORK,
});

const valueIn = (settings: AppSettings | null, scope: Scope, field: string) =>
  scopeValues(settings as unknown as LayeredSettings, scope)?.[field];

/** The value the window shows. */
const shown = (scope: Scope, field: string) =>
  valueIn(useSettingsStore.getState().settings, scope, field);

/** A backend that stores a value when it is asked to, upon which every
 * window reads the settings, and whose answers come when the test lets
 * them: a write's by its number, and the reads', too, once they are held. */
const lateBackend = async (
  refuses: (value: unknown) => boolean = () => false,
) => {
  await renderPage(<></>, { settings: START });
  let stored = START;
  let holding = false;
  const writes: (() => void)[] = [];
  const reads: (() => void)[] = [];
  const store = (next: AppSettings) => {
    stored = next;
    setBackendSettings(stored);
    mockCommand("getAppSettings", read);
    void useSettingsStore.getState().refreshSettings();
  };
  const read = () => {
    const now = structuredClone(stored);
    if (!holding) return Promise.resolve(ok(now));
    return new Promise<ReturnType<typeof ok<AppSettings>>>((resolve) =>
      reads.push(() => resolve(ok(now))),
    );
  };
  const take = (
    scope: Scope,
    field: string,
    value: unknown,
    asked: unknown,
  ) => {
    const answer = refuses(asked)
      ? err<string>("The disk is full")
      : ok<null>(null);
    if (answer.status === "ok") store(withValue(stored, scope, field, value));
    return new Promise<typeof answer>((resolve) =>
      writes.push(() => resolve(answer)),
    );
  };
  mockCommand("getAppSettings", read);
  mockCommand("setProfileValue", (scope, field, value) =>
    take(scope, field, value, value),
  );
  mockCommand("setProfileEntry", (scope, field, id, entry) => {
    const held = valueIn(stored, scope, field);
    const next = Array.isArray(held)
      ? held.map((item) => (item.id === id ? entry : item))
      : { ...(held as object), [id]: entry };
    return take(scope, field, next, entry);
  });
  return {
    stored: (scope: Scope, field: string) => valueIn(stored, scope, field),
    uses: async (id: string) => {
      await act(async () => store({ ...stored, active_profile_id: id }));
      await settle();
    },
    answersWrite: async (number: number) => {
      await act(async () => writes[number]());
      await settle();
    },
    holdsReads: () => {
      holding = true;
    },
    /** Answers the read that waits longest. */
    answersRead: async () => {
      const waiting = reads.shift();
      if (!waiting) throw new Error("no read waits");
      await act(async () => waiting());
      await settle();
    },
    /** From now on every read is answered at once, those that wait too. */
    answersReads: async () => {
      holding = false;
      await act(async () => reads.splice(0).forEach((waiting) => waiting()));
      await settle();
    },
    /** Answers all that waits, and what is asked upon that. */
    answersAll: async () => {
      holding = false;
      for (let next = 0; next < writes.length || reads.length > 0; ) {
        const waiting = [...writes.slice(next), ...reads.splice(0)];
        next = writes.length;
        await act(async () => waiting.forEach((answer) => answer()));
        await settle();
      }
    },
  };
};

const give = async (scope: Scope, field: string, value: unknown) => {
  await act(async () => {
    void writeValue(scope, field, value);
  });
  await settle();
};

/** Every value the window shows from now on until it is asked for them. */
const seenFrom = (scope: Scope, field: string) => {
  const seen = new Set<unknown>();
  const stop = useSettingsStore.subscribe(() => {
    seen.add(shown(scope, field));
  });
  return () => {
    stop();
    return [...seen];
  };
};

describe.each([
  ["a profile", work],
  ["the defaults", DEFAULTS_SCOPE],
] as [string, Scope][])("two changes in %s in a row", (_name, scope) => {
  test("of one value: the last one stays, whichever answer comes first", async () => {
    const backend = await lateBackend();
    await give(scope, VOLUME, 0.4);
    await give(scope, VOLUME, 0.7);
    const seen = seenFrom(scope, VOLUME);

    await backend.answersWrite(1);
    await backend.answersWrite(0);

    expect(seen()).toEqual([0.7]);
    expect(backend.stored(scope, VOLUME)).toBe(0.7);
    expect(shown(scope, VOLUME)).toBe(0.7);
  });

  test("of one list: each entry is stored, also with a read that began before in between", async () => {
    const backend = await lateBackend();
    const add = (language: string) =>
      give(scope, LANGUAGES, [
        ...(shown(scope, LANGUAGES) as string[]),
        language,
      ]);

    backend.holdsReads();
    await add("fr");
    await add("it");
    // The read that began after the first change and before the second.
    await backend.answersRead();
    await add("es");
    await backend.answersWrite(2);
    await backend.answersWrite(0);
    await backend.answersWrite(1);
    await backend.answersReads();

    const all = ["de", "fr", "it", "es"];
    expect(backend.stored(scope, LANGUAGES)).toEqual(all);
    expect(shown(scope, LANGUAGES)).toEqual(all);
  });

  test("of one entry: a provider's format leaves the address given right before", async () => {
    const backend = await lateBackend();
    const { result } = renderHook(() => useSettings(), {
      wrapper: ({ children }) => (
        <SettingsScopeProvider scope={scope}>{children}</SettingsScopeProvider>
      ),
    });
    const base_url = "http://127.0.0.1:2222/v1";

    backend.holdsReads();
    await act(async () => {
      void result.current.updatePostProcessBaseUrl("custom", base_url);
    });
    await settle();
    await act(async () => {
      void result.current.updatePostProcessApiFormat("custom", "anthropic");
    });
    await settle();
    await backend.answersAll();

    const both = [{ ...CUSTOM, base_url, api_format: "anthropic" }];
    expect(backend.stored(scope, PROVIDERS)).toEqual(both);
    expect(shown(scope, PROVIDERS)).toEqual(both);
  });
});

describe("a value of a profile the backend refuses", () => {
  test("goes back alone: a change made meanwhile stays, and one notice tells it", async () => {
    const backend = await lateBackend((value) => value === 0.4);
    await give(work, VOLUME, 0.4);
    expect(shown(work, VOLUME)).toBe(0.4);
    backend.holdsReads();
    await backend.answersWrite(0);
    await give(work, ENTRIES, 5);

    // The read after the refusal began before the other change.
    await backend.answersRead();
    expect(shown(work, VOLUME)).toBe(1);
    expect(shown(work, ENTRIES)).toBe(5);

    await backend.answersWrite(1);
    await backend.answersReads();
    expect(backend.stored(work, ENTRIES)).toBe(5);
    expect(backend.stored(work, VOLUME)).toBe(1);
    expect(shown(work, ENTRIES)).toBe(5);
    expect(shown(work, VOLUME)).toBe(1);
    expect(raisedNotices()).toEqual([
      "Couldn't save the change | The disk is full",
    ]);
  });

  test("doesn't take a newer value of the same field with it", async () => {
    const backend = await lateBackend((value) => value === 0.4);
    await give(work, VOLUME, 0.4);
    await give(work, VOLUME, 0.7);
    const seen = seenFrom(work, VOLUME);
    await backend.answersWrite(0);
    await backend.answersWrite(1);
    expect(seen()).toEqual([0.7]);
    expect(backend.stored(work, VOLUME)).toBe(0.7);
    expect(shown(work, VOLUME)).toBe(0.7);
    expect(raisedNotices().length).toBe(1);
  });
});

test("the profile in use changes before the answer: the value lands in the one it was given for", async () => {
  const backend = await lateBackend();
  await give(home, ENTRIES, 5);
  await backend.uses(HOME);
  await backend.uses(WORK);
  await backend.answersWrite(0);
  expect(callsOf("setProfileValue")).toEqual([[home, ENTRIES, 5]]);
  expect(backend.stored(home, ENTRIES)).toBe(5);
  expect(backend.stored(work, ENTRIES)).toBe(3);
  expect(shown(home, ENTRIES)).toBe(5);
  expect(shown(work, ENTRIES)).toBe(3);
});
