// DanyWhere: a local model too large for this computer says so where it
// would be downloaded, with what it needs and what there is, offers the
// largest one that fits, and downloads only after a second, named step.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { acceptEntryWrites, press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  answerLocalModels,
  answerOffer,
  answerStatus,
  e4bModel,
  gemma26bModel,
  localModel,
  notReady,
  offerOf,
  offeredModel,
  readyLocal,
  setupSettings,
} from "@/test/postProcessSetupFixtures";
import type { LocalModelStatus, OfferedModel, SetupStatus } from "@/bindings";
import type { SetupAnswers } from "@/lib/postProcessSetup/questions";
import { useLocalModelStore } from "@/stores/localModelStore";
import { useSettingsStore } from "@/stores/settingsStore";

const LARGE = "gemma-4-26b-a4b-local";
const PROFILE = "profile_1795300000001";
const NOWHERE: SetupAnswers = { texts_may_go: "nowhere" };

/** Gemma 4 26B-A4B where the graphics may use 14 GB: too little memory. */
const tooLarge = (more: Partial<OfferedModel> = {}): OfferedModel =>
  offeredModel(LARGE, [], {
    fit: "too_little_memory",
    fits: false,
    offered: false,
    suitable: false,
    shortage: {
      need_bytes: 16.4 * GiB,
      have_bytes: 14 * GiB,
      graphics: false,
    },
    ...more,
  });

const answer = (
  models: LocalModelStatus[],
  large: OfferedModel = tooLarge(),
) => {
  answerLocalModels(models);
  answerOffer(
    offerOf([offeredModel("gemma-4-12b"), offeredModel("gemma-4-e4b"), large]),
  );
};

const three = (large: Partial<LocalModelStatus> = {}) => [
  localModel(),
  e4bModel(),
  gemma26bModel(large),
];

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });
const plainDownload = () =>
  button(/^(Download|Continue|Try again|Download .* and set up)$/);

/** The page with `model` stored for the provider `local`. */
const render = async (
  model: string,
  {
    status = notReady(),
    provider = "local",
    answers = NOWHERE,
    scope = DEFAULTS_SCOPE,
  }: {
    status?: SetupStatus;
    provider?: string;
    answers?: SetupAnswers | null;
    scope?: typeof DEFAULTS_SCOPE;
  } = {},
) => {
  answerStatus(status);
  mockCommand("downloadLocalModel", async () => ok(null));
  mockCommand("applyPostProcessChoice", async () => ok(null));
  const values = {
    post_process_provider_id: provider,
    post_process_models: { local: model },
  };
  const settings = setupSettings(answers, {
    defaults: values,
    profiles: [{ id: PROFILE, name: "Work", values }],
  });
  await renderPage(<PostProcessingSettings />, { settings, scope });
  acceptEntryWrites(settings);
  await openProviders();
};

/** The provider's form: the setup's "All providers …", a profile's row. */
const openProviders = async () => {
  await settle();
  const toggle = screen
    .queryAllByRole("button")
    .find((candidate) =>
      /(All providers|Alle Anbieter|^Provider)/.test(
        candidate.textContent ?? "",
      ),
    );
  if (toggle?.getAttribute("aria-expanded") === "false") await press(toggle);
  await settle();
};

const downloads = () => callsOf("downloadLocalModel").map(([id]) => id);

const chooseAnyway = async () => {
  await press(button("Download anyway …")!);
  await press(button("Download 13 GB although it is too large")!);
};

beforeEach(() => {
  setOsType("macos");
  useLocalModelStore.setState({ offer: null, offerRead: false });
});

describe("the chosen model is too large for this computer", () => {
  test("the place says what it needs and what there is", async () => {
    answer(three());
    await render(LARGE);
    expect(visibleText()).toContain(
      "Gemma 4 26B-A4B needs 16.4 GB of memory, and this computer has 14.0 GB for a model. It is too large for this computer.",
    );
    expect(plainDownload() === null).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("downloading anyway takes a second, named step", async () => {
    answer(three());
    await render(LARGE);
    await press(button("Download anyway …")!);
    expect(downloads()).toEqual([]);
    await press(button("Download 13 GB although it is too large")!);
    expect(downloads()).toEqual([LARGE]);
  });

  test("the largest model that fits is offered and chosen", async () => {
    answer(three());
    await render(LARGE);
    await press(button("Use Gemma 4 12B instead")!);
    expect(downloads()).toEqual(["gemma-4-12b"]);
    expect(callsOf("setProfileEntry")).toEqual([
      [{ kind: "defaults" }, "post_process_models", "local", "gemma-4-12b"],
    ]);
  });

  test("the largest that fits, not the first in the list", async () => {
    answerLocalModels([e4bModel(), localModel(), gemma26bModel()]);
    answerOffer(
      offerOf([
        offeredModel("gemma-4-e4b"),
        offeredModel("gemma-4-12b"),
        tooLarge(),
      ]),
    );
    await render(LARGE);
    expect(button("Use Gemma 4 12B instead") === null).toBe(false);
    expect(button("Use Gemma 4 E4B instead") === null).toBe(true);
  });

  test("none fits: said, nothing else offered", async () => {
    answerLocalModels(three());
    answerOffer(
      offerOf([
        offeredModel("gemma-4-12b", [], {
          fit: "too_little_memory",
          fits: false,
        }),
        offeredModel("gemma-4-e4b", [], {
          fit: "too_little_memory",
          fits: false,
        }),
        tooLarge(),
      ]),
    );
    await render(LARGE);
    expect(visibleText()).toContain("No local model fits this computer.");
    expect(button(/^Use .* instead$/) === null).toBe(true);
  });

  test("only the processor would run it: it names the graphics memory", async () => {
    answer(
      three(),
      tooLarge({
        fit: "cpu",
        shortage: {
          need_bytes: 16.4 * GiB,
          have_bytes: 8 * GiB,
          graphics: true,
        },
      }),
    );
    await render(LARGE);
    expect(visibleText()).toContain(
      "Gemma 4 26B-A4B needs 16.4 GB of graphics memory, and this computer's graphics has 8.0 GB.",
    );
    expect(plainDownload() === null).toBe(true);
  });

  test("a profile's own model", async () => {
    answer(three());
    await render(LARGE, { scope: { kind: "profile", id: PROFILE } as never });
    expect(visibleText()).toContain("It is too large for this computer.");
    expect(plainDownload() === null).toBe(true);
    await chooseAnyway();
    expect(downloads()).toEqual([LARGE]);
  });

  test("the setup's connected card", async () => {
    answer(three());
    await render(LARGE, {
      status: readyLocal({
        model: LARGE,
        way: { kind: "local_model", model: LARGE },
      }),
    });
    const change = button("Change …");
    if (change?.getAttribute("aria-expanded") === "false") await press(change);
    expect(plainDownload() === null).toBe(true);
    expect(button("Download anyway …") === null).toBe(false);
  });

  test("the connected card's other model is chosen and fetched", async () => {
    answer(three());
    await render(LARGE, {
      status: readyLocal({
        model: LARGE,
        way: { kind: "local_model", model: LARGE },
      }),
    });
    const change = button("Change …");
    if (change?.getAttribute("aria-expanded") === "false") await press(change);
    await press(screen.getAllByRole("button", { name: /^Use .* instead$/ })[0]);
    await settle();
    // Only the model, as the menu does: finishing a way would also turn
    // post-processing on where the person set it to never.
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    expect(callsOf("setProfileEntry")).toEqual([
      [DEFAULTS_SCOPE, "post_process_models", "local", "gemma-4-12b"],
    ]);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(downloads()).toEqual(["gemma-4-12b"]);
  });

  test("downloading anyway shows the progress, still with the warning", async () => {
    answer(three({ downloading: true }));
    await render(LARGE);
    expect(visibleText()).toContain("It is too large for this computer.");
    expect(button("Cancel") === null).toBe(false);
    expect(button("Download anyway …") === null).toBe(true);
  });

  test("an interrupted download doesn't go on by a plain button", async () => {
    answer(three({ partial_bytes: 2 * GiB }));
    await render(LARGE);
    expect(plainDownload() === null).toBe(true);
    expect(button("Download anyway …") === null).toBe(false);
  });

  test("choosing the provider starts no download of it by itself", async () => {
    answer(three());
    await render(LARGE, { provider: "openai" });
    await useLocalModelStore.getState().ensureDownloaded(LARGE);
    await settle();
    expect(downloads()).toEqual([]);
  });

  test("downloaded and usable: explained, stays, nothing deleted", async () => {
    answer(three({ downloaded: true, activity: { state: "ready" } }));
    await render(LARGE);
    expect(visibleText()).toContain(
      "It is downloaded and stays in use; it may be slow or fail to load.",
    );
    expect(visibleText()).toContain("Downloaded and ready.");
    expect(callsOf("deleteLocalModel")).toEqual([]);
  });

  test("downloaded and unusable: says why, the file stays", async () => {
    answer(three({ downloaded: true, unavailable: "does_not_fit" }));
    await render(LARGE);
    expect(visibleText()).toContain(
      "It is downloaded, but DanyWhere can't use it on this computer. The file stays until you delete it.",
    );
    expect(button("Use Gemma 4 12B instead") === null).toBe(false);
    expect(callsOf("deleteLocalModel")).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    answer(three());
    await render(LARGE);
    expect(visibleText()).toContain("ist für diesen Computer zu groß");
    expect(rawTextIn()).toEqual([]);
    await switchTestLanguage("en");
  });
});

/** Both other models judged as `more` says, beside the one too large. */
const others = (more: Partial<OfferedModel>, large = tooLarge()) =>
  answerOffer(
    offerOf([
      offeredModel("gemma-4-12b", [], { fits: false, ...more }),
      offeredModel("gemma-4-e4b", [], { fits: false, ...more }),
      large,
    ]),
  );

describe("at the edges", () => {
  test("a double click is no second step", async () => {
    answer(three());
    await render(LARGE);
    const anyway = button("Download anyway …")!;
    await act(async () => {
      fireEvent.click(anyway, { detail: 1 });
    });
    await act(async () => {
      fireEvent.click(anyway, { detail: 2 });
    });
    await settle();
    expect(downloads()).toEqual([]);
    await press(button("Download 13 GB although it is too large")!);
    expect(downloads()).toEqual([LARGE]);
  });

  test("the first step for one model is none for another", async () => {
    answerLocalModels(three());
    others({ fit: "too_little_memory" });
    await render(LARGE);
    await press(button("Download anyway …")!);
    await act(async () => {
      const { settings, setSettings } = useSettingsStore.getState();
      const models = { local: "gemma-4-12b" };
      setSettings({
        ...settings!,
        post_process_models: models,
        default_values: {
          ...settings!.default_values,
          post_process_models: models,
        },
      } as typeof settings & object);
    });
    await settle();
    expect(visibleText()).toContain("Gemma 4 12B is too large");
    expect(button("Download anyway …") === null).toBe(false);
  });

  test("a need just above what there is never reads as the same number", async () => {
    answer(
      three(),
      tooLarge({
        shortage: {
          need_bytes: Math.round(14.04 * GiB),
          have_bytes: Math.round(13.96 * GiB),
          graphics: false,
        },
      }),
    );
    await render(LARGE);
    expect(visibleText()).toContain(
      "needs 14.1 GB of memory, and this computer has 13.9 GB for a model",
    );
  });

  test("others that only lack disk space aren't too large", async () => {
    answerLocalModels(three());
    others({ fit: "too_little_disk" });
    await render(LARGE);
    expect(visibleText()).toContain("It is too large for this computer.");
    expect(visibleText()).not.toContain("No local model fits this computer.");
    expect(button(/^Use .* instead$/) === null).toBe(true);
  });

  test("one DanyWhere would never start here isn't offered for download", async () => {
    const unavailable = "too_little_memory" as const;
    answerLocalModels([
      localModel({ unavailable }),
      e4bModel({ unavailable }),
      gemma26bModel({ unavailable }),
    ]);
    others({ fit: "too_little_memory" });
    await render(LARGE);
    expect(visibleText()).toContain("It is too large for this computer.");
    expect(button("Download anyway …") === null).toBe(true);
  });

  test("a model left while its fit was still asked for isn't downloaded", async () => {
    answerLocalModels(three());
    let answered = () => {};
    const asked = new Promise<void>((done) => (answered = done));
    mockCommand("getLocalModelOffer", async () => {
      await asked;
      return offerOf([
        offeredModel("gemma-4-12b"),
        offeredModel("gemma-4-e4b"),
        tooLarge(),
      ]);
    });
    mockCommand("downloadLocalModel", async () => ok(null));
    const store = useLocalModelStore.getState();
    const first = store.ensureDownloaded("gemma-4-12b");
    await settle();
    await store.dropAutoDownload("gemma-4-12b", new Set(["gemma-4-e4b"]));
    const second = store.ensureDownloaded("gemma-4-e4b");
    await settle();
    answered();
    await Promise.all([first, second]);
    expect(downloads()).toEqual(["gemma-4-e4b"]);
  });
});

/** The offer with `large` as its entry of Gemma 4 26B-A4B. */
const offerWith = (large: OfferedModel) =>
  offerOf([offeredModel("gemma-4-12b"), offeredModel("gemma-4-e4b"), large]);

/** Picks the entry that starts with `name` in the menu that shows `shown`. */
const pick = async (shown: string, name: string) => {
  const menu = screen
    .queryAllByRole("combobox")
    .find((candidate) => candidate.textContent === shown);
  expect(menu === undefined).toBe(false);
  await press(menu!);
  // A model's name also stands alone, in the hidden field: the entry says
  // more.
  const [entry] = screen
    .queryAllByRole("option")
    .filter((candidate) => candidate.textContent?.startsWith(name) === true)
    .sort((a, b) => b.textContent!.length - a.textContent!.length);
  expect(entry === undefined).toBe(false);
  await press(entry!);
  await settle();
};

/** The offer comes only once the function it gives is called. */
const offerLater = (large: OfferedModel) => {
  let come = () => {};
  const asked = new Promise<void>((done) => (come = done));
  mockCommand("getLocalModelOffer", async () => {
    await asked;
    return offerWith(large);
  });
  return async () => {
    await act(async () => come());
    await settle();
  };
};

describe.each([
  ["the default settings", DEFAULTS_SCOPE],
  ["a profile", { kind: "profile", id: PROFILE } as never],
])("a choice in %s downloads nothing before the warning", (_, scope) => {
  const warned = () => {
    expect(downloads()).toEqual([]);
    expect(visibleText()).toContain("It is too large for this computer.");
    expect(button("Use Gemma 4 12B instead") === null).toBe(false);
  };

  test("the provider, with a model too large stored for it", async () => {
    answer(three());
    await render(LARGE, { provider: "openai", scope });
    await pick("OpenAI", "DanyWhere (local)");
    warned();
  });

  test("the model, before the computer was asked what fits", async () => {
    answerLocalModels(three());
    const come = offerLater(tooLarge());
    await render("gemma-4-12b", { scope });
    await pick("Gemma 4 12B", "Gemma 4 26B-A4B");
    const before = downloads();
    await come();
    expect(before).toEqual([]);
    warned();
  });

  // On Windows and Linux another program may hold the graphics memory by
  // now.
  test("the provider, where the model still fitted a while ago", async () => {
    answerLocalModels(three());
    const come = offerLater(tooLarge());
    useLocalModelStore.setState({
      offer: offerWith(offeredModel(LARGE)),
      offerRead: true,
    });
    await render(LARGE, { provider: "openai", scope });
    await pick("OpenAI", "DanyWhere (local)");
    const before = downloads();
    await come();
    expect(before).toEqual([]);
    warned();
  });

  test("the model, where it still fitted a while ago", async () => {
    answerLocalModels(three());
    const come = offerLater(tooLarge());
    useLocalModelStore.setState({
      offer: offerWith(offeredModel(LARGE)),
      offerRead: true,
    });
    await render("gemma-4-12b", { scope });
    await pick("Gemma 4 12B", "Gemma 4 26B-A4B");
    const before = downloads();
    await come();
    expect(before).toEqual([]);
    warned();
  });

  test("nothing chosen: a stored model, as an import leaves it", async () => {
    answer(three({ partial_bytes: 2 * GiB }));
    await render(LARGE, { scope });
    warned();
  });
});

describe("a model that fits", () => {
  test("is downloaded once it is chosen", async () => {
    answer(three(), offeredModel(LARGE));
    await render("gemma-4-12b");
    await pick("Gemma 4 12B", "Gemma 4 26B-A4B");
    expect(downloads()).toEqual([LARGE]);
    expect(visibleText()).not.toContain("too large for this computer");
  });

  test("keeps its plain button", async () => {
    answer(three());
    await render("gemma-4-12b");
    expect(button("Download") === null).toBe(false);
    expect(visibleText()).not.toContain("too large for this computer");
  });
});
