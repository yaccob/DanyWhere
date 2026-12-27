// DanyWhere: what is begun in a field and not confirmed (no Enter, no
// button) belongs to the profile it was begun in: another profile's page
// never shows it, and it is there again once its profile's page is, also
// after another page (`useScopedDraft`). A question or a recording of keys
// begun for a profile ends as its page turns to another one.
import { openPanel } from "@/test/workflowPanels";
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { AppSettings, WorkflowView } from "@/bindings";
import SettingsWindow from "./SettingsWindow";
import views from "./components/settings/workflow/testdata/views.json";
import i18n from "@/i18n";
import type { NavLocation, ProfilePage } from "@/lib/navigation";
import type { Scope } from "@/lib/profileScope";
import {
  openLocation,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { prompt, settingsWith, wordList } from "@/test/fixtures";
import {
  press,
  pressKeys,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { asWindow } from "@/test/windows";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const work: Scope = { kind: "profile", id: WORK };
const LIST = "word_list_1795306966443";
const OTHER_LIST = "word_list_1795306966999";

const page = (profileId: string, which: ProfilePage): NavLocation => ({
  kind: "profile",
  profileId,
  page: which,
});

/** The window's setup is long done. Both profiles follow the defaults, two
 * word lists among them. */
const start = async ({ homeOwn = [] }: { homeOwn?: string[] } = {}) => {
  setOsType("macos");
  for (const permission of ["accessibility", "microphone"]) {
    mockIpc(
      `plugin:macos-permissions|check_${permission}_permission`,
      () => true,
    );
  }
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [], has_more: false }),
  );
  mockCommand("listApplications", async () => []);
  let stored = settingsWith({
    app: {
      onboarding_completed: true,
      post_process_prompts: [prompt("prompt_1795300000009", "Tidy")],
    },
    defaults: {
      word_lists: [
        { ...wordList(LIST, "Names"), words: ["Ada"] },
        { ...wordList(OTHER_LIST, "Places"), words: [] },
      ],
      active_word_list_id: LIST,
    },
    profiles: [
      { id: WORK, name: "Work" },
      { id: HOME, name: "Home", own: homeOwn },
    ],
    activeProfileId: WORK,
  });
  const store = (next: AppSettings) => {
    stored = next;
    setBackendSettings(next);
    return ok(null);
  };
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: stored });
  mockCommand("setProfileValue", async (scope, field, value) =>
    store(withValue(stored, scope, field, value)),
  );
  mockCommand("setProfileEntry", async (scope, field, id, entry) => {
    const values = (scope.kind === "defaults"
      ? stored.default_values
      : stored.profiles?.find((p) => p.id === scope.id)
          ?.values) as unknown as Record<string, { id: string }[]>;
    const list = values[field];
    const next = entry as unknown as { id: string };
    return store(
      withValue(
        stored,
        scope,
        field,
        list.some((item) => item.id === id)
          ? list.map((item) => (item.id === id ? next : item))
          : [...list, next],
      ),
    );
  });
  return {
    settings: () => stored,
    /** Stores `next` as a command's answer: the page reads it again. */
    answerWith: store,
    store: async (next: AppSettings) => {
      store(next);
      await act(async () => useSettingsStore.getState().refreshSettings());
      await settle();
    },
  };
};

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

/** Turns the page although a dialog is open, which `openLocation` refuses:
 * as where the page's profile goes away. */
const turnTo = async (location: NavLocation) => {
  await act(async () => useNavigationRequest.getState().open(location));
  await settle();
};

const type = async (field: HTMLInputElement, value: string) => {
  await act(async () => {
    field.focus();
    fireEvent.change(field, { target: { value } });
  });
};

const enter = async (field: HTMLInputElement) => {
  await act(async () => {
    fireEvent.keyDown(field, { key: "Enter" });
  });
  await settle();
};

/** The fields a word is typed into on "Advanced", in the page's order: the
 * word list, the profile's additional words, the chosen list's. */
const wordFields = () =>
  screen.getAllByPlaceholderText(
    i18n.t("settings.advanced.customWords.placeholder"),
  ) as HTMLInputElement[];
const word = (at: number) => () => wordFields()[at];
/** The field for a list's name: a new one's, else the chosen one's. */
const listName = () =>
  screen.getByPlaceholderText(
    i18n.t("settings.advanced.wordLists.namePlaceholder"),
  ) as HTMLInputElement;
const newList = () =>
  screen.getByRole("button", {
    name: i18n.t("settings.advanced.wordLists.createNew"),
  });
const createButton = () =>
  screen.queryByRole("button", {
    name: i18n.t("settings.advanced.wordLists.create"),
  });
const listShown = () =>
  screen
    .getByRole("combobox", {
      name: i18n.t("settings.profileView.fields.wordLists"),
    })
    .textContent?.trim();

describe("a word begun in one profile", () => {
  for (const [name, at, field] of [
    ["for the word list", 0, "custom_words"],
    ["for the profile's additional words", 1, "profile_words"],
  ] as const) {
    test(`${name}: not in the other profile, and there again in its own`, async () => {
      await start();
      await show(page(WORK, "advanced"));
      await type(word(at)(), "Zwetschge");
      await show(page(HOME, "advanced"));
      expect(word(at)().value).toBe("");
      await enter(word(at)());
      expect(callsOf("setProfileValue")).toEqual([]);

      await show(page(WORK, "advanced"));
      expect(word(at)().value).toBe("Zwetschge");
      await enter(word(at)());
      expect(callsOf("setProfileValue")).toEqual([
        [work, field, ["Zwetschge"]],
      ]);
      expect(word(at)().value).toBe("");
      expect(rawTextIn()).toEqual([]);
    });
  }

  test("is there again after another page too, and the defaults don't show it", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await type(word(0)(), "Zwetschge");
    await show({ kind: "defaults", page: "advanced" });
    expect(word(0)().value).toBe("");
    await show({ kind: "history" });
    await show(page(WORK, "advanced"));
    expect(word(0)().value).toBe("Zwetschge");
  });

  test("each profile keeps its own", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await type(word(1)(), "Büro");
    await show(page(HOME, "advanced"));
    await type(word(1)(), "Garten");
    await show(page(WORK, "advanced"));
    expect(word(1)().value).toBe("Büro");
    await show(page(HOME, "advanced"));
    expect(word(1)().value).toBe("Garten");
  });

  test("goes with its profile, and a word that waits holds a restart up until then", async () => {
    const backend = await start();
    const told = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];
    await show(page(WORK, "advanced"));
    await type(word(1)(), "Büro");
    await show(page(HOME, "advanced"));
    expect(told()).toBe(true);
    await act(async () =>
      emitEvent("unsavedInputAsked", { asked: 4, leave_field: false }),
    );
    expect(callsOf("answerUnsavedInput")).toEqual([[4, true]]);

    const now = backend.settings();
    await backend.store({
      ...now,
      profiles: now.profiles?.filter((p) => p.id !== WORK),
      active_profile_id: HOME,
    });
    expect(told()).toBe(false);
  });
});

describe("in the additional word lists", () => {
  test("the open form for a new list stays with its profile", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await press(newList());
    await type(listName(), "Kunden");
    await show(page(HOME, "advanced"));
    expect(createButton() === null).toBe(true);
    expect(listName().value).toBe("Names");

    await show(page(WORK, "advanced"));
    expect(listName().value).toBe("Kunden");
    await press(createButton()!);
    const [scope, field, , entry] = callsOf("setProfileEntry")[0];
    expect([scope, field, (entry as { name: string }).name]).toEqual([
      work,
      "word_lists",
      "Kunden",
    ]);
    expect(createButton() === null).toBe(true);
    expect(listShown()).toBe("Kunden");
  });

  test("a list made once another profile shows closes the form it was asked in, and no other's", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await press(newList());
    await type(listName(), "Kunden");
    let answer = () => {};
    mockCommand(
      "setProfileEntry",
      () => new Promise((done) => (answer = () => done(ok(null)))),
    );
    await enter(listName());
    await show(page(HOME, "advanced"));
    await press(newList());
    await type(listName(), "Pflanzen");
    await act(async () => answer());
    await settle();
    expect(createButton() === null).toBe(false);
    expect(listName().value).toBe("Pflanzen");
    await show(page(WORK, "advanced"));
    expect(createButton() === null).toBe(true);
  });

  test("another name begun for a list both profiles follow stays with its profile", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await type(listName(), "Names of clients");
    await show(page(HOME, "advanced"));
    expect(listName().value).toBe("Names");
    await show(page(WORK, "advanced"));
    expect(listName().value).toBe("Names of clients");
  });

  test("a word begun for a list comes back with that list", async () => {
    await start();
    await show(page(WORK, "advanced"));
    await press(
      screen.getByRole("combobox", {
        name: i18n.t("settings.profileView.fields.wordLists"),
      }),
    );
    await press(screen.getByRole("option", { name: "Places" }));
    await type(word(2)(), "Graz");
    await show(page(HOME, "advanced"));
    expect(word(2)().value).toBe("");
    expect(listShown()).toBe("Names");

    await show(page(WORK, "advanced"));
    expect(listShown()).toBe("Places");
    expect(word(2)().value).toBe("Graz");
    await enter(word(2)());
    expect(callsOf("setProfileEntry")).toEqual([
      [
        work,
        "word_lists",
        OTHER_LIST,
        { id: OTHER_LIST, name: "Places", words: ["Graz"] },
      ],
    ]);
  });
});

describe("a word begun for one list", () => {
  const choose = async (list: string) => {
    await press(
      screen.getByRole("combobox", {
        name: i18n.t("settings.profileView.fields.wordLists"),
      }),
    );
    await press(screen.getByRole("option", { name: list }));
  };
  const told = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];
  const begin = async () => {
    const backend = await start();
    await show(page(WORK, "advanced"));
    expect(listShown()).toBe("Names");
    await type(word(2)(), "Graz");
    return backend;
  };

  test("is not in a list made meanwhile, and there again in its own", async () => {
    await begin();
    await press(newList());
    await type(listName(), "Kunden");
    await press(createButton()!);
    expect(listShown()).toBe("Kunden");
    expect(word(2)().value).toBe("");
    const made = callsOf("setProfileEntry").length;
    await enter(word(2)());
    expect(callsOf("setProfileEntry").length).toBe(made);

    await choose("Names");
    expect(word(2)().value).toBe("Graz");
    await enter(word(2)());
    expect(callsOf("setProfileEntry").slice(made)).toEqual([
      [
        work,
        "word_lists",
        LIST,
        { id: LIST, name: "Names", words: ["Ada", "Graz"] },
      ],
    ]);
  });

  test("is not in another list chosen; each list keeps its own", async () => {
    await begin();
    await choose("Places");
    expect(word(2)().value).toBe("");
    await type(word(2)(), "Linz");
    await choose("Names");
    expect(word(2)().value).toBe("Graz");
    await choose("Places");
    expect(word(2)().value).toBe("Linz");
  });

  test("goes with its list, and holds a restart up until then", async () => {
    const backend = await begin();
    mockCommand("deleteWordList", async (scope, id) => {
      const lists = backend.settings().profiles!.find((p) => p.id === WORK)!
        .values.word_lists;
      backend.answerWith(
        withValue(
          backend.settings(),
          scope,
          "word_lists",
          lists.filter((list) => list.id !== id),
        ),
      );
      return ok({
        scope,
        list: lists.find((list) => list.id === id)!,
        order: lists.map((list) => list.id),
        followed: true,
        active: true,
        active_own: false,
        off_in: [],
      });
    });
    expect(told()).toBe(true);
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.advanced.wordLists.delete"),
      }),
    );
    expect(listShown()).toBe("Places");
    expect(word(2)().value).toBe("");
    expect(told()).toBe(false);
  });

  test("goes with a list that is deleted while another profile shows, and so does another name begun for it", async () => {
    const backend = await begin();
    await type(listName(), "Names of clients");
    await show(page(HOME, "advanced"));
    await type(word(2)(), "Wien");
    expect(told()).toBe(true);
    const without = (values: AppSettings["default_values"]) => ({
      ...values!,
      word_lists: values!.word_lists.filter((list) => list.id !== LIST),
    });
    const now = backend.settings();
    await backend.store({
      ...now,
      default_values: without(now.default_values),
      profiles: now.profiles?.map((p) =>
        p.id === WORK ? { ...p, values: without(p.values) } : p,
      ),
    });
    // Home holds the list as its own still, and its word with it.
    expect(word(2)().value).toBe("Wien");
    expect(told()).toBe(true);
    await type(word(2)(), "");
    expect(told()).toBe(false);
    await show(page(WORK, "advanced"));
    expect(listShown()).toBe("Places");
    expect(listName().value).toBe("Places");
    expect(word(2)().value).toBe("");
  });
});

test("an application's id begun in one profile stays there, on its page and in the overview", async () => {
  await start();
  const ids = () =>
    screen.getAllByPlaceholderText(
      i18n.t("settings.profiles.apps.idPlaceholder"),
    ) as HTMLInputElement[];
  await show(page(WORK, "profile"));
  await type(ids()[0], "com.example.editor");
  await show(page(HOME, "profile"));
  expect(ids()[0].value).toBe("");
  await show({ kind: "profiles" });
  expect(ids().map((field) => field.value)).toEqual(["com.example.editor", ""]);
  await show(page(WORK, "profile"));
  expect(ids()[0].value).toBe("com.example.editor");
});

/** The page "Workflow" of every scope: the factory's picture. */
const mockWorkflow = () => {
  const defaults = {
    earlier_dictations: false,
    pieces: {
      text: { along: true, after: "disabled" },
      context: { along: true, after: "kept" },
    },
  };
  mockCommand("getWorkflowView", async () =>
    ok(structuredClone(views["factory-macos"]) as unknown as WorkflowView),
  );
  mockCommand("getWorkflowEditing", async () => ({
    editable: true,
    runs: true,
    changed: false,
    hold_ms: 300,
    own_entries: 0,
    circles: [0],
    circle_names: [],
    keys_at: [],
    exits: [],
    defaults,
    factory: defaults,
    parameters: [],
  }));
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
};
const workflowShown = () =>
  screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });

/** Opens the field of a new exit from rest, by the list. */
const beginExit = async () => {
  expect(screen.queryAllByTestId("workflow-add").length).toBe(0);
  const list = await screen.findByTestId(
    "workflow-list",
    {},
    { timeout: 10_000 },
  );
  if (!list.closest("details")!.open)
    await press(screen.getByText(i18n.t("settings.workflow.list.title")));
  await press(
    within(list).getByRole("button", {
      name: i18n.t("settings.workflow.edit.addFrom", {
        circle: i18n.t("settings.workflow.list.circleNumber", { n: 0 }),
      }),
    }),
  );
};
const chooseKey = () =>
  press(
    within(screen.getByTestId("workflow-add")).getByRole("button", {
      name: i18n.t("settings.workflow.edit.chooseKey"),
    }),
  );

describe("on the page Workflow", () => {
  test("an exit begun in one profile stays there with its key", async () => {
    await start();
    mockWorkflow();
    const form = () => screen.queryByTestId("workflow-add");
    await show(page(WORK, "workflow"));
    await workflowShown();
    await beginExit();
    await chooseKey();
    await pressKeys("ControlLeft", "KeyE");
    expect(form()!.textContent).not.toContain(
      i18n.t("settings.workflow.edit.noKeyYet"),
    );
    const begun = form()!.textContent;

    await show(page(HOME, "workflow"));
    await workflowShown();
    expect(form() === null).toBe(true);
    await beginExit();
    expect(form()!.textContent === begun).toBe(false);

    await show(page(WORK, "workflow"));
    await workflowShown();
    await beginExit();
    expect(form()!.textContent === begun).toBe(true);
    await press(
      within(form()!).getByRole("button", {
        name: i18n.t("settings.workflow.edit.addConfirm"),
      }),
    );
    const [scope, edit] = callsOf("editWorkflow")[0];
    expect(scope).toEqual(work);
    expect(JSON.stringify(edit)).toContain('"keys":"ctrl+e"');
    expect(form() === null).toBe(true);
  }, 30_000);

  test("a key being recorded for one profile is recorded for no other", async () => {
    await start();
    mockWorkflow();
    await show(page(WORK, "workflow"));
    await workflowShown();
    await beginExit();
    await chooseKey();
    await show(page(HOME, "workflow"));
    await workflowShown();
    expect(callsOf("resumeAllBindings").length).toBe(1);
    await pressKeys("ControlLeft", "KeyE");
    await show(page(WORK, "workflow"));
    await workflowShown();
    await beginExit();
    expect(screen.getByTestId("workflow-add").textContent).toContain(
      i18n.t("settings.workflow.edit.noKeyYet"),
    );
  }, 30_000);

  test("an exit begun in a profile goes once the workflow it follows is replaced, not one begun in a workflow of its own", async () => {
    await start({ homeOwn: ["workflow"] });
    mockWorkflow();
    mockCommand("applyWorkflowTemplate", async () => ok({}));
    const form = () => screen.queryByTestId("workflow-add");
    for (const profile of [WORK, HOME]) {
      await show(page(profile, "workflow"));
      await workflowShown();
      await beginExit();
      await chooseKey();
      await pressKeys("ControlLeft", "KeyE");
      expect(form()!.textContent).not.toContain(
        i18n.t("settings.workflow.edit.noKeyYet"),
      );
    }

    await show({ kind: "defaults", page: "workflow" });
    await workflowShown();
    await openPanel("template");
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.workflow.templates.names.separate_keys"),
      }),
    );
    await press(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: i18n.t("settings.workflow.templates.yes"),
      }),
    );
    expect(callsOf("applyWorkflowTemplate").length).toBe(1);

    await show(page(HOME, "workflow"));
    await workflowShown();
    await beginExit();
    expect(form()!.textContent).not.toContain(
      i18n.t("settings.workflow.edit.noKeyYet"),
    );
    await show(page(WORK, "workflow"));
    await workflowShown();
    await beginExit();
    expect(form()!.textContent).toContain(
      i18n.t("settings.workflow.edit.noKeyYet"),
    );
  }, 30_000);

  test("a template asked about in one profile replaces no other's workflow", async () => {
    await start();
    mockWorkflow();
    await show(page(WORK, "workflow"));
    await workflowShown();
    await openPanel("template");
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.workflow.templates.names.separate_keys"),
      }),
    );
    expect(screen.queryAllByRole("alertdialog").length).toBe(1);
    await show(page(HOME, "workflow"));
    await workflowShown();
    await openPanel("template");
    expect(screen.queryAllByRole("alertdialog").length).toBe(0);
  }, 30_000);
});

test("Cancel's keys being recorded for one profile are stored for no other", async () => {
  await start();
  await show(page(WORK, "general"));
  await press(
    screen.getByRole("button", {
      name: /^Change Cancel Shortcut, now/,
    }),
  );
  expect(callsOf("suspendAllBindings").length).toBe(1);
  await show(page(HOME, "general"));
  expect(callsOf("resumeAllBindings").length).toBe(1);
  await pressKeys("ControlLeft", "KeyE");
  expect(callsOf("setProfileEntry")).toEqual([]);
});

describe("a dialog of one profile closes with its page", () => {
  test("renaming and deleting", async () => {
    await start();
    for (const action of ["rename", "delete"]) {
      await show(page(WORK, "profile"));
      await press(
        screen.getByRole("button", {
          name: i18n.t(`settings.profiles.${action}`),
        }),
      );
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      await turnTo(page(HOME, "profile"));
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      await show(page(WORK, "profile"));
      expect(screen.queryAllByRole("dialog").length).toBe(0);
    }
  });

  test("the password for its export", async () => {
    await start();
    mockCommand("profileExportNeedsPassword", async () => ok(true));
    await show(page(WORK, "profile"));
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.profileTransfer.export"),
      }),
    );
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    await turnTo(page(HOME, "profile"));
    expect(screen.queryAllByRole("dialog").length).toBe(0);
  });

  test("taking its page back to the defaults", async () => {
    const backend = await start();
    const now = structuredClone(backend.settings());
    for (const profile of now.profiles ?? [])
      profile.own = ["custom_words", "profile_words"];
    await backend.store(now);
    await show(page(WORK, "advanced"));
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.profileView.page.reset"),
      }),
    );
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    await turnTo(page(HOME, "advanced"));
    expect(screen.queryAllByRole("dialog").length).toBe(0);
  });
});

test("a limit refused in one profile marks no other's field", async () => {
  await start();
  const limit = () =>
    document.querySelectorAll<HTMLInputElement>(
      "[data-context-limits] input",
    )[1];
  await show(page(WORK, "postprocessing"));
  await type(limit(), "many");
  await show(page(HOME, "postprocessing"));
  expect(limit().getAttribute("aria-invalid")).toBe("false");
});

test("a prompt being written is the library's, which every profile shares: it stays open", async () => {
  await start();
  const name = () =>
    screen.getByPlaceholderText(
      i18n.t("settings.postProcessing.prompts.promptLabelPlaceholder"),
    ) as HTMLInputElement;
  await show(page(WORK, "postprocessing"));
  await press(
    screen.getByRole("button", {
      name: i18n.t("settings.postProcessing.prompts.createNew"),
    }),
  );
  await type(name(), "Short");
  await show(page(HOME, "postprocessing"));
  expect(name().value).toBe("Short");
});
