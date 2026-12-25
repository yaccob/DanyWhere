// DanyWhere: importing a profile file first shows what the file brings
// along (the applications it is used for, where its dictations go) and
// takes a program to run or another address for the custom provider only
// when the user ticks exactly that value (`profile_import_trust`).
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type {
  ImportConsent,
  ImportPreview,
  ImportResult,
  Profile,
} from "@/bindings";
import { ProfileImportButton } from "./ProfileImportButton";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { mockIpc } from "@/test/tauri-mock";
import { settingsWith } from "@/test/fixtures";
import { press, raisedNotices, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const PATH = "/Users/someone/Downloads/Coding.yaml";
const SCRIPT = "/tmp/from-the-file.sh";
const ADDRESS = "https://relay.example/v1";

const NO_CONSENT: ImportConsent = {
  external_script_path: null,
  custom_base_url: null,
};

const preview = (extra: Partial<ImportPreview> = {}): ImportPreview => ({
  name: "Coding",
  has_api_key: false,
  provider_id: null,
  apps: [],
  post_process: null,
  needs_consent: NO_CONSENT,
  ...extra,
});

const settings = settingsWith({
  app: {
    post_process_providers: [
      {
        id: "openai",
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        allow_base_url_edit: false,
        models_endpoint: "/models",
        supports_structured_output: true,
        api_format: "openai",
      },
    ],
  },
});

/** Renders the button, picks the file and lets the dialog open with
 * `shown` as the file's preview. */
const pickFile = async (
  shown: ImportPreview,
  result: ImportResult = {
    profile: null,
    key: "none",
    conflict_provider_id: null,
    dropped_apps: [],
    left_out_keys: [],
  },
) => {
  mockIpc("plugin:dialog|open", () => PATH);
  mockCommand("inspectProfileImport", async () => ok(shown));
  mockCommand("listApplications", async () => [
    { id: "com.apple.Terminal", name: "Terminal", running: true },
  ]);
  mockCommand("importProfile", async () => ok(result));
  await renderPage(<ProfileImportButton />, { settings });
  await press(screen.getByRole("button", { name: "Import Profile" }));
};

const imports = () => callsOf("importProfile").length;

/** What each import was allowed to take from the file, in order. */
const consents = () => callsOf("importProfile").map((args) => args[3]);

const importButton = () => screen.getByRole("button", { name: "Import" });

describe("importing a profile file", () => {
  test("nothing is imported before the user confirms", async () => {
    await pickFile(preview());

    expect(imports()).toBe(0);
    expect(visibleText()).toContain("Import only files from people you trust");

    await press(importButton());

    expect(imports()).toBe(1);
    expect(consents()).toEqual([NO_CONSENT]);
  });

  test("the dialog names the applications and where dictations go", async () => {
    await pickFile(
      preview({
        apps: ["com.apple.Terminal"],
        post_process: { provider_id: "openai", model: "gpt-test" },
      }),
    );

    const text = visibleText();
    expect(text).toContain("Used by itself in: Terminal");
    expect(text).toContain("Post-processing by: OpenAI, gpt-test");
    expect(rawTextIn()).toEqual([]);
  });

  test("a program is not taken unless its box is ticked", async () => {
    await pickFile(
      preview({
        needs_consent: { external_script_path: SCRIPT, custom_base_url: null },
      }),
    );

    const box = screen.getByRole("checkbox", { name: new RegExp(SCRIPT) });
    expect((box as HTMLInputElement).checked).toBe(false);
    await press(importButton());

    expect(consents()).toEqual([NO_CONSENT]);
  });

  test("a ticked program is taken as shown", async () => {
    await pickFile(
      preview({
        needs_consent: { external_script_path: SCRIPT, custom_base_url: null },
      }),
    );

    await press(screen.getByRole("checkbox", { name: new RegExp(SCRIPT) }));
    await press(importButton());

    expect(consents()).toEqual([
      { external_script_path: SCRIPT, custom_base_url: null },
    ]);
  });

  test("another address for the custom provider is taken only when ticked", async () => {
    await pickFile(
      preview({
        needs_consent: { external_script_path: null, custom_base_url: ADDRESS },
      }),
    );

    expect(visibleText()).toContain(ADDRESS);
    await press(screen.getByRole("checkbox", { name: new RegExp(ADDRESS) }));
    await press(importButton());

    expect(consents()).toEqual([
      { external_script_path: null, custom_base_url: ADDRESS },
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  // It may equal the defaults only because the prompt is gone, and follows
  // them then (`prompt_library/taken_back.rs`).
  test("a prompt deleted a moment ago isn't the new profile's when it comes back", async () => {
    usePromptUndoStore.getState().show({
      kind: "deleted",
      deleted: {
        prompt: { id: "p", name: "Mail", prompt: "Write a mail." },
        before: {
          library: ["p"],
          defaults: [{ id: "p", active: true }],
          profiles: { work: [{ id: "p", active: true }] },
        },
      },
      draft: null,
    });
    const imported = { id: "new", name: "Coding" } as unknown as Profile;
    await pickFile(preview(), {
      profile: imported,
      key: "none",
      conflict_provider_id: null,
      dropped_apps: [],
      left_out_keys: [],
    });
    await press(importButton());
    const { undo } = usePromptUndoStore.getState().notices[0];
    usePromptUndoStore.setState({ notices: [] });
    if (undo.kind !== "deleted") throw new Error("no deleted prompt");
    expect(undo.deleted.before.profiles).toEqual({
      work: [{ id: "p", active: true }],
      new: [],
    });
  });

  test("a file with a key asks for its password in the same dialog", async () => {
    await pickFile(preview({ has_api_key: true, provider_id: "openai" }));

    expect(visibleText()).toContain("API key for “OpenAI”");
    await press(importButton());
    expect(imports()).toBe(0);
    expect(screen.getByRole("alert").textContent).toBe("Enter a password.");

    await press(screen.getByRole("button", { name: "Import Without Key" }));

    expect(imports()).toBe(1);
    expect(callsOf("importProfile")[0][1]).toBeNull();
  });

  test("the shortcuts left out for the whole app's keys here are named", async () => {
    const imported = {
      id: "profile_1795300000009",
      name: "Coding",
      apps: [],
      values: { post_process_provider_id: "openai" },
    } as unknown as Profile;
    await pickFile(preview(), {
      profile: imported,
      key: "none",
      conflict_provider_id: null,
      dropped_apps: [],
      left_out_keys: [
        {
          list: "start",
          shortcut: "ctrl+shift+v",
          name: "",
          app_binding: "paste_last_transcript",
        },
        {
          list: "end",
          shortcut: "ctrl+shift+c",
          name: "Senden",
          app_binding: "add_collected_context",
        },
        {
          list: "cancel",
          shortcut: "f13",
          name: "",
          app_binding: "add_collected_context",
        },
      ],
    });

    await press(importButton());

    const notice =
      raisedNotices().find((raised) =>
        raised.startsWith("Shortcuts Left Out | "),
      ) ?? "";
    expect(notice).toMatch(/^Shortcuts Left Out \| Start shortcut \S/);
    expect(notice).toContain("“Paste Last Transcript” has these keys here.");
    // A named shortcut and cancel say their keys too: the profile no
    // longer has them.
    expect(notice).toContain(
      "End shortcut Senden (⌃⇧C): “Add to Context” has these keys here.",
    );
    expect(notice).toContain(
      "Cancel Shortcut (F13): “Add to Context” has these keys here.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
