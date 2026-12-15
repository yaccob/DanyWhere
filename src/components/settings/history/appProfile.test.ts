import assert from "node:assert/strict";
import type { AppSettings, HistoryEntry, Profile } from "@/bindings";
import { appProfileOffer } from "./appProfile";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const OUTLOOK = "com.microsoft.Outlook";
const MAIL = "profile_1795300000001";

const ready = {
  post_process_mode: "always" as const,
  post_process_provider_id: "anthropic",
  post_process_providers: [
    { id: "anthropic", label: "Anthropic", base_url: "https://api" },
    { id: "openai", label: "OpenAI", base_url: "https://api" },
  ],
  post_process_models: { anthropic: "claude" },
  post_process_prompts: [{ id: "p1", name: "Clean", prompt: "Fix it" }],
  post_process_prompt_order: [{ id: "p1", active: true }],
};

/** "Mail" for Outlook with `values` over `ready`'s. */
const mail = (values: Record<string, unknown> = {}): Profile =>
  ({
    id: MAIL,
    name: "Mail",
    apps: [OUTLOOK],
    values: { ...ready, ...values },
  }) as unknown as Profile;

const settings = (
  rest: Record<string, unknown> = {},
  profile: Profile = mail(),
): Partial<AppSettings> =>
  ({
    ...ready,
    active_profile_id: "default",
    profile_auto_by_app: true,
    profiles: [profile],
    ...rest,
  }) as unknown as Partial<AppSettings>;

const entry = (
  appId: string | null,
  appName: string | null = "Outlook",
): Pick<HistoryEntry, "window_context"> => ({
  window_context: {
    window_app_id: appId,
    window_app_name: appName,
    window_title: "Inbox",
    context_requested: false,
    context_entry_ids: [],
    sent_as_context_at: null,
    word_replacements: [],
  },
});

check("an application assigned to another profile gets the item", () => {
  const offer = appProfileOffer(settings(), entry(OUTLOOK));
  assert.equal(offer?.profile.id, MAIL);
  assert.equal(offer?.app, "Outlook");
  assert.equal(offer?.blocked, null);
});
check("without the application's name, its id", () => {
  assert.equal(appProfileOffer(settings(), entry(OUTLOOK, null))?.app, OUTLOOK);
});
check("no item where the application has the profile in use", () => {
  assert.equal(
    appProfileOffer(settings({ active_profile_id: MAIL }), entry(OUTLOOK)),
    null,
  );
  // Without an assignment: the profile in use.
  assert.equal(appProfileOffer(settings(), entry("com.apple.Notes")), null);
});
check("no item without an application or choosing by application", () => {
  assert.equal(appProfileOffer(settings(), entry(null)), null);
  assert.equal(appProfileOffer(settings(), entry("")), null);
  assert.equal(
    appProfileOffer(settings({ profile_auto_by_app: false }), entry(OUTLOOK)),
    null,
  );
  assert.equal(appProfileOffer(null, entry(OUTLOOK)), null);
});
check("the wand's reasons, applied to that profile", () => {
  const blocked = (values: Record<string, unknown>) =>
    appProfileOffer(settings({}, mail(values)), entry(OUTLOOK))?.blocked;
  assert.equal(blocked({ post_process_mode: "never" }), "off");
  assert.equal(blocked({ post_process_provider_id: "" }), "no_provider");
  assert.equal(blocked({ post_process_provider_id: "gone" }), "no_provider");
  assert.equal(blocked({ post_process_models: {} }), "no_model");
  assert.equal(
    blocked({ post_process_prompt_order: [{ id: "p1", active: false }] }),
    "no_prompt",
  );
});
check("the profile in use doesn't decide whether that one can run", () => {
  const offer = appProfileOffer(
    settings({ post_process_mode: "never", post_process_models: {} }),
    entry(OUTLOOK),
  );
  assert.equal(offer?.blocked, null);
});
check("a model of the server's own runs without a provider there", () => {
  const offer = appProfileOffer(
    settings(
      {
        server_address: "wss://server.example:8443",
        server_enabled: true,
        server_post_processing: { kind: "model", id: "gemma-4-12b" },
      },
      mail({ post_process_provider_id: "" }),
    ),
    entry(OUTLOOK),
  );
  assert.equal(offer?.blocked, null);
});

if (failures > 0) {
  console.error(`appProfile: ${failures} check(s) failed`);
  process.exit(1);
}
console.log("appProfile: all assertions passed");
