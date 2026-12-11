// Whether a model of a server's own post-processes the dictations, by the
// application's settings alone: the core's rule `needs_no_provider`
// (src-tauri/crates/danywhere-core/src/post_process_place.rs), with the
// cases of its tests `only_a_model_of_the_servers_own_needs_no_provider`,
// `without_a_server_set_the_setting_changes_nothing` and
// `with_the_server_switched_off_the_setting_changes_nothing`, for a
// DanyWhere server and for a Sharplight server.
// Run with `bun src/lib/postProcessSetup/serverModel.test.ts`.
import assert from "node:assert/strict";
import type { ServerFallback, ServerPostProcessing } from "@/bindings";
import {
  providerBesideServer,
  serverModelInUse,
  serverModelName,
  type ServerModelSettings,
} from "./serverModel";

let checks = 0;
const failures: string[] = [];
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

const ADDRESS = "wss://server.example:8443";
const GEMMA: ServerPostProcessing = { kind: "model", id: "gemma-4-12b" };
const FORWARD: ServerPostProcessing = { kind: "forward" };
const OFF: ServerPostProcessing = { kind: "off" };

/** The settings with a DanyWhere server's address entered and the switch
 * "Use Server" as it comes, on. */
const withAServerSet = (server_post_processing?: ServerPostProcessing) => ({
  server_address: ADDRESS,
  server_enabled: true,
  server_post_processing,
});

// `only_a_model_of_the_servers_own_needs_no_provider`
check("as it comes, with a server set, no model of the server's", () => {
  assert.equal(serverModelInUse(withAServerSet()), null);
  assert.equal(serverModelInUse(withAServerSet(OFF)), null);
});
check(
  "handing on to the profile's provider is no model of the server's",
  () => {
    assert.equal(serverModelInUse(withAServerSet(FORWARD)), null);
  },
);
check("a model of the server's own is in use, by its id", () => {
  assert.equal(serverModelInUse(withAServerSet(GEMMA)), "gemma-4-12b");
  assert.equal(
    serverModelInUse(withAServerSet({ kind: "model", id: "ministral-3-14b" })),
    "ministral-3-14b",
  );
});

// `without_a_server_set_the_setting_changes_nothing`: the setting is left
// from a server that was set once.
check("without a server's address the setting changes nothing", () => {
  for (const setting of [GEMMA, FORWARD]) {
    for (const address of ["", "   "]) {
      assert.equal(
        serverModelInUse({
          ...withAServerSet(setting),
          server_address: address,
        }),
        null,
        `${setting.kind} ${JSON.stringify(address)}`,
      );
    }
  }
  assert.equal(
    serverModelInUse({ server_enabled: true, server_post_processing: GEMMA }),
    null,
    "no address at all",
  );
});

// `with_the_server_switched_off_the_setting_changes_nothing`: the address
// and the setting stay stored.
check("with the server switched off the setting changes nothing", () => {
  for (const setting of [GEMMA, FORWARD]) {
    assert.equal(
      serverModelInUse({ ...withAServerSet(setting), server_enabled: false }),
      null,
      setting.kind,
    );
  }
});
check("switched on again, the setting counts as it did", () => {
  const off = { ...withAServerSet(GEMMA), server_enabled: false };
  assert.equal(serverModelInUse(off), null);
  assert.equal(
    serverModelInUse({ ...off, server_enabled: true }),
    "gemma-4-12b",
  );
  assert.equal(
    serverModelInUse({ ...withAServerSet(FORWARD), server_enabled: true }),
    null,
  );
});

// `speech_server::server_in_use`: the address counts without the spaces
// around it, and the switch is on as it comes.
check("an address with spaces around it is an address", () => {
  assert.equal(
    serverModelInUse({
      ...withAServerSet(GEMMA),
      server_address: `  ${ADDRESS} `,
    }),
    "gemma-4-12b",
  );
});
check("the switch Use Server is on where the settings don't say", () => {
  assert.equal(
    serverModelInUse({
      server_address: ADDRESS,
      server_post_processing: GEMMA,
    }),
    "gemma-4-12b",
  );
});

check("no settings, no model", () => {
  assert.equal(serverModelInUse(null), null);
  assert.equal(serverModelInUse(undefined), null);
  assert.equal(serverModelInUse({}), null);
});

// What a ready provider is for while a model of the server's own
// post-processes (user, 2026-12-08, "92: a"), by the application's setting
// `server_post_processing_fallback` (the core's `ServerFallback`).
check("the provider as the way back steps in", () => {
  assert.equal(
    providerBesideServer({
      ...withAServerSet(GEMMA),
      server_post_processing_fallback: "profile_provider",
    }),
    "steps_in",
  );
});
check("with the text as dictated as the way back, it isn't asked", () => {
  assert.equal(
    providerBesideServer({
      ...withAServerSet(GEMMA),
      server_post_processing_fallback: "keep_text",
    }),
    "not_asked",
  );
  // As it comes: the text as dictated.
  assert.equal(providerBesideServer(withAServerSet(GEMMA)), "not_asked");
});
check("without a model of the server's in use the provider has no role", () => {
  const others = [
    {},
    withAServerSet(),
    withAServerSet(OFF),
    withAServerSet(FORWARD),
    { ...withAServerSet(GEMMA), server_enabled: false },
    { ...withAServerSet(GEMMA), server_address: "" },
    { ...withAServerSet(GEMMA), server_address: "   " },
  ];
  for (const server of others) {
    for (const fallback of ["profile_provider", "keep_text"] as const) {
      assert.equal(
        providerBesideServer({
          ...server,
          server_post_processing_fallback: fallback,
        }),
        null,
        `${JSON.stringify(server)} ${fallback}`,
      );
    }
  }
  assert.equal(providerBesideServer(null), null);
  assert.equal(providerBesideServer(undefined), null);
});

// A Sharplight server chosen (`server_kind`) post-processes like a
// DanyWhere server with a model of its own: the core's `server_set` holds
// for `sharplight_server::sharplight_in_use` too, which reads the
// Sharplight server's own address, `sharplight_address`, and the switch
// "Use Server". A Sharplight server hands nothing on, but that is the
// backend's offer; "forward" is no model of the server's either way.
const SHARPLIGHT_ADDRESS = "https://api.danywhere.net/v1";
type SharplightSettings = ServerModelSettings & {
  sharplight_address?: string;
  server_post_processing_fallback?: ServerFallback;
};
/** The settings with a Sharplight server chosen at the address it comes
 * with (DanyWhere's own) and the switch "Use Server" on; `more` changes
 * them. */
const withASharplightServer = (
  server_post_processing?: ServerPostProcessing,
  more: Partial<SharplightSettings> = {},
): SharplightSettings => ({
  server_kind: "sharplight",
  sharplight_address: SHARPLIGHT_ADDRESS,
  server_enabled: true,
  server_post_processing,
  ...more,
});

check("a model of a Sharplight server's own is in use, by its id", () => {
  assert.equal(serverModelInUse(withASharplightServer(GEMMA)), "gemma-4-12b");
  assert.equal(
    serverModelInUse(
      withASharplightServer({ kind: "model", id: "ministral-3-14b" }),
    ),
    "ministral-3-14b",
  );
});
check(
  "a Sharplight server's address counts without the spaces around it, and without one the setting changes nothing",
  () => {
    assert.equal(
      serverModelInUse(
        withASharplightServer(GEMMA, {
          sharplight_address: `  ${SHARPLIGHT_ADDRESS} `,
        }),
      ),
      "gemma-4-12b",
    );
    for (const address of ["", "   "]) {
      assert.equal(
        serverModelInUse(
          withASharplightServer(GEMMA, { sharplight_address: address }),
        ),
        null,
        JSON.stringify(address),
      );
    }
  },
);
check("switched off, a Sharplight server's setting changes nothing", () => {
  const off = withASharplightServer(GEMMA, { server_enabled: false });
  assert.equal(serverModelInUse(off), null);
  assert.equal(
    serverModelInUse({ ...off, server_enabled: true }),
    "gemma-4-12b",
  );
});
check(
  "where the settings don't say, the switch is on and the address is DanyWhere's own",
  () => {
    const bare: ServerModelSettings = {
      server_kind: "sharplight",
      server_post_processing: GEMMA,
    };
    assert.equal(serverModelInUse(bare), "gemma-4-12b");
  },
);
check("each kind of server counts with its own address alone", () => {
  // A Sharplight server without its address: a DanyWhere server's address
  // stored from before doesn't stand in.
  assert.equal(
    serverModelInUse(
      withASharplightServer(GEMMA, {
        sharplight_address: "",
        server_address: ADDRESS,
      }),
    ),
    null,
  );
  // A DanyWhere server without its address: the Sharplight server's
  // doesn't stand in either.
  assert.equal(
    serverModelInUse(
      withASharplightServer(GEMMA, {
        server_kind: "danywhere",
        server_address: "",
      }),
    ),
    null,
  );
  // Back to a DanyWhere server with its address, the setting counts as it
  // did.
  assert.equal(
    serverModelInUse({ ...withAServerSet(GEMMA), server_kind: "danywhere" }),
    "gemma-4-12b",
  );
});
check(
  "with a Sharplight server, handing on and this computer are no model of the server's",
  () => {
    assert.equal(serverModelInUse(withASharplightServer(FORWARD)), null);
    assert.equal(serverModelInUse(withASharplightServer(OFF)), null);
    assert.equal(serverModelInUse(withASharplightServer()), null);
  },
);
check(
  "beside a model of a Sharplight server's own, the provider steps in or isn't asked, as with a DanyWhere server",
  () => {
    assert.equal(
      providerBesideServer(
        withASharplightServer(GEMMA, {
          server_post_processing_fallback: "profile_provider",
        }),
      ),
      "steps_in",
    );
    assert.equal(
      providerBesideServer(
        withASharplightServer(GEMMA, {
          server_post_processing_fallback: "keep_text",
        }),
      ),
      "not_asked",
    );
    assert.equal(
      providerBesideServer(
        withASharplightServer(GEMMA, {
          server_enabled: false,
          server_post_processing_fallback: "profile_provider",
        }),
      ),
      null,
    );
  },
);

// The names of the server's models (253 a): the app's list of local models
// knows Gemma 4 12B, DanyWhere's server's own table Gemma 4 26B, and any
// other short name is made readable, so none shows as its bare alias.
const LOCAL_MODELS = [{ model_id: "gemma-4-12b", name: "Gemma 4 12B" }];
check("a model the app could run itself goes by the app's name", () => {
  assert.equal(serverModelName(LOCAL_MODELS, "gemma-4-12b"), "Gemma 4 12B");
});
check("Gemma 4 26B goes by its name", () => {
  assert.equal(serverModelName(LOCAL_MODELS, "gemma-4-26b-a4b"), "Gemma 4 26B");
  assert.equal(serverModelName(null, "gemma-4-26b-a4b"), "Gemma 4 26B");
});
check("a model neither knows is never shown as its bare alias", () => {
  assert.equal(
    serverModelName(LOCAL_MODELS, "gemma-5-31b-a6b"),
    "Gemma 5 31B A6B",
  );
  assert.equal(serverModelName(LOCAL_MODELS, "qwen3-32b"), "Qwen3 32B");
  assert.equal(
    serverModelName(LOCAL_MODELS, "ministral_3_14b"),
    "Ministral 3 14B",
  );
});
check("a name that isn't a short alias stays as the server lists it", () => {
  assert.equal(
    serverModelName(LOCAL_MODELS, "catalog.gemma-4-12b-it-qat.q4-0-gguf"),
    "catalog.gemma-4-12b-it-qat.q4-0-gguf",
  );
  assert.equal(serverModelName(LOCAL_MODELS, "mistral"), "mistral");
});

if (failures.length) {
  console.error(`serverModel: ${failures.length} of ${checks} checks failed:`);
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(1);
}
console.log(`serverModel: ${checks} of ${checks} checks passed`);
