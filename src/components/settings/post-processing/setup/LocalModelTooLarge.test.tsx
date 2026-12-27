// DanyWhere: a local model too large for this computer says so where it
// would be downloaded, with what it needs and what there is, offers the
// largest one that fits, and downloads only after a second, named step.
import { beforeEach, describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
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

const LARGE = "gemma-4-26b-a4b-local";
const PROFILE = "profile_1795300000001";
const NOWHERE: SetupAnswers = { texts_may_go: "nowhere" };

/** Gemma 4 26B-A4B as a 24 GB Mac judges it: too little memory. */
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
  await renderPage(<PostProcessingSettings />, {
    settings: setupSettings(answers, {
      defaults: values,
      profiles: [{ id: PROFILE, name: "Work", values }],
    }),
    scope,
    acceptWrites: true,
  });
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
    expect(callsOf("applyPostProcessChoice").map(([c]) => c.model)).toEqual([
      "gemma-4-12b",
    ]);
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

describe("a model that fits", () => {
  test("keeps its plain button", async () => {
    answer(three());
    await render("gemma-4-12b");
    expect(button("Download") === null).toBe(false);
    expect(visibleText()).not.toContain("too large for this computer");
  });
});
