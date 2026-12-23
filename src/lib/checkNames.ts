/**
 * DanyWhere: the step "Check names" (`check_names`) of a workflow's end
 * in words: whom the check of the word lists' names asks in a scope, by
 * the backend's one rule (`word_list_check::whom`, the command
 * `get_word_list_check_asks`), and whether the text leaves this computer
 * for it. An end without post-processing still sends its text out where
 * it checks the names, which the page Workflow says beside the step.
 */
import type { CheckAsks } from "@/bindings";
import { providerInSentence, providerName } from "@/lib/displayNames";
import { providerLocation } from "@/lib/providerLocation";

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** A provider of the settings, as far as the words need it. */
export interface KnownProvider {
  id: string;
  label: string;
  base_url: string;
}

/** What the step does in a scope: it asks `who`, and the text leaves this
 * computer where `leaves`; or it checks nothing, for `reason`. */
export type CheckNamesWords =
  | { kind: "asks"; who: string; leaves: boolean }
  | { kind: "not"; reason: string };

export const STEP = "check_names";

/** The step's words for `asks` (`null`: not answered yet), with the
 * settings' providers. `takesLists`: the name of the speech model where it
 * takes the word lists itself while it recognizes (Whisper): nobody is
 * asked then. A provider on this computer (DanyWhere's local
 * model, a server of the person's own at localhost) keeps the text here;
 * every server and any other provider gets it. */
export function checkNamesWords(
  asks: CheckAsks | null,
  providers: KnownProvider[],
  t: Translate,
  takesLists: string | null = null,
): CheckNamesWords | null {
  if (asks === null) return null;
  if (takesLists !== null)
    return {
      kind: "not",
      reason: t("settings.advanced.wordLists.modelUses", { model: takesLists }),
    };
  const known = (id: string) =>
    providers.find((p) => p.id === id) ?? { id, label: id, base_url: "" };
  const name = (id: string) => providerName(known(id), t);
  switch (asks.kind) {
    case "provider":
      return {
        kind: "asks",
        who: providerInSentence(name(asks.provider_id), t),
        leaves: providerLocation(known(asks.provider_id)) === "cloud",
      };
    case "server": {
      const server = asks.own_service
        ? t("settings.workflow.checkNames.ownServer")
        : asks.name;
      return {
        kind: "asks",
        who: asks.provider_id
          ? t("settings.workflow.checkNames.through", {
              server,
              provider: providerInSentence(name(asks.provider_id), t),
            })
          : server,
        leaves: true,
      };
    }
    case "unsupported":
      return {
        kind: "not",
        reason: t("settings.advanced.wordLists.llmCheckNotWith", {
          provider: name(asks.provider_id),
        }),
      };
    case "server_cant_check":
      return {
        kind: "not",
        reason: t("settings.advanced.wordLists.llmCheckServerTooOld", {
          server: asks.name,
          page: t("sidebar.server"),
          fallback: t("settings.advanced.serverPostProcessing.fallback.label"),
          choice: t(
            "settings.advanced.serverPostProcessing.fallback.profileProvider",
          ),
          provider: name(asks.provider_id),
        }),
      };
    case "never":
      return {
        kind: "not",
        reason: t("settings.advanced.wordLists.llmCheckNever", {
          mode: t("settings.postProcessing.mode.options.never"),
        }),
      };
    default:
      return {
        kind: "not",
        reason: t("settings.advanced.wordLists.llmCheckNeedsModel"),
      };
  }
}

/** Whether `steps`, an exit's, may take the step: it recognizes, doesn't
 * post-process and doesn't check yet (the core's checks
 * `check-names-place` and `check-names-beside-post-process`). */
export function mayCheckNames(steps: { do: string }[]): boolean {
  return (
    steps.some((step) => step.do === "recognize") &&
    !steps.some((step) => step.do.startsWith("post_process")) &&
    !steps.some((step) => step.do === STEP)
  );
}

/** Whether `steps` post-process: the step is offered grey there, since
 * post-processing gets the word lists itself. */
export function postProcesses(steps: { do: string }[]): boolean {
  return steps.some((step) => step.do.startsWith("post_process"));
}

/** `steps` with the check right after the recognition. */
export function withCheckNames<S extends { do: string }>(
  steps: S[],
  make: () => S,
): S[] {
  const at = steps.findIndex((step) => step.do === "recognize");
  if (at < 0) return steps;
  const next = [...steps];
  next.splice(at + 1, 0, make());
  return next;
}
