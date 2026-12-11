// Whether a model of a DanyWhere server's own post-processes the
// dictations, by the application's settings alone: the core's rule
// `needs_no_provider` (src-tauri/crates/danywhere-core/src/post_process_place.rs),
// with the cases of its tests
// `only_a_model_of_the_servers_own_needs_no_provider`,
// `without_a_server_set_the_setting_changes_nothing` and
// `with_the_server_switched_off_the_setting_changes_nothing`.
// Run with `bun src/lib/postProcessSetup/serverModel.test.ts`.
import assert from "node:assert/strict";
import type { ServerPostProcessing } from "@/bindings";
import { providerBesideServer, serverModelInUse } from "./serverModel";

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

// A Sharplight server chosen (`server_kind`): `server_in_use` names no
// DanyWhere server then, whatever its address, and a Sharplight server
// post-processes nothing for DanyWhere.
check(
  "with a Sharplight server chosen no model of a server's own is in use",
  () => {
    assert.equal(
      serverModelInUse({ ...withAServerSet(GEMMA), server_kind: "sharplight" }),
      null,
    );
    assert.equal(
      providerBesideServer({
        ...withAServerSet(GEMMA),
        server_kind: "sharplight",
        server_post_processing_fallback: "profile_provider",
      }),
      null,
    );
    // Back to a DanyWhere server, the setting counts as it did.
    assert.equal(
      serverModelInUse({ ...withAServerSet(GEMMA), server_kind: "danywhere" }),
      "gemma-4-12b",
    );
  },
);

if (failures.length) {
  console.error(`serverModel: ${failures.length} of ${checks} checks failed:`);
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(1);
}
console.log(`serverModel: ${checks} of ${checks} checks passed`);
