// DanyWhere: whether post-processing can run with a scope's settings, as the
// backend checks it before it sends anything (`post_process_ready` in
// src-tauri/src/post_process_setup.rs). The defaults' readiness comes from
// `get_post_process_setup_status`; a profile's page has only its settings.
import type { AppSettings, Readiness } from "@/bindings";
import { LOCAL_PROVIDER_ID } from "./localModel";

/** The providers that need no key: a server of one's own, Apple
 * Intelligence and DanyWhere's own models; ChatGPT needs its sign-in
 * instead (`needs_key`). */
const WITHOUT_KEY = new Set([
  "custom",
  "apple_intelligence",
  "chatgpt",
  LOCAL_PROVIDER_ID,
]);

type ReadinessSettings = Partial<
  Pick<
    AppSettings,
    | "post_process_provider_id"
    | "post_process_providers"
    | "post_process_models"
    | "post_process_api_keys"
    | "chatgpt_signed_in"
  >
>;

/** Whether provider `providerId` has no model to post-process with when
 * `model` is stored for it (the backend's `post_process_setup::lacks_model`):
 * a blank or missing id, except for DanyWhere's own provider, which then
 * runs the suggested model (sidecar qa 2026-12-04_1255). */
export const lacksModel = (
  providerId: string,
  model: string | null | undefined,
): boolean => providerId !== LOCAL_PROVIDER_ID && !model?.trim();

/** What post-processing lacks with `settings` (the values of the scope
 * shown), or "ready". Whether DanyWhere's own model is on this computer
 * only the backend knows; a profile's page counts it as there. */
export const postProcessReadiness = (
  settings: ReadinessSettings | null | undefined,
): Readiness => {
  const id = settings?.post_process_provider_id;
  const provider = settings?.post_process_providers?.find((p) => p.id === id);
  if (!id || !provider) return "provider";
  if (lacksModel(id, settings?.post_process_models?.[id])) return "model";
  if (id === "chatgpt") {
    return settings.chatgpt_signed_in ? "ready" : "sign_in";
  }
  if (!WITHOUT_KEY.has(id) && !settings.post_process_api_keys?.[id]?.trim()) {
    return "key";
  }
  return "ready";
};
