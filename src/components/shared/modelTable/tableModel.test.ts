import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import type { ModelInfo } from "@/bindings";
import { toTableModel } from "./tableModel";

// A model placed in the models folder by hand, as the backend lists it: no
// download address, run from the models dir while its file is there.
const custom: ModelInfo = {
  id: "my-model",
  name: "My Model",
  description: "Not officially supported",
  filename: "my-model.gguf",
  source: "Local",
  size_mb: 465,
  is_downloaded: true,
  is_downloading: false,
  partial_size: 0,
  accuracy_score: 0,
  speed_score: 0,
  supports_translation: true,
  is_recommended: false,
  supported_languages: ["en", "de"],
  supports_language_selection: true,
  is_custom: true,
  supports_streaming: false,
  supports_language_detection: true,
  supports_vocabulary: true,
};
const catalog: ModelInfo = {
  ...custom,
  id: "someone/whisper-x-gguf/whisper-x.gguf",
  filename: "whisper-x.gguf",
  is_custom: false,
  source: {
    HuggingFace: { repo_id: "someone/whisper-x-gguf", revision: "main" },
  },
};
const t = ((key: string) => key) as unknown as TFunction;

const failures: string[] = [];
const expect = (what: string, actual: unknown, expected: unknown) => {
  if (actual !== expected)
    failures.push(`${what}: ${actual}, expected ${expected}`);
};
expect("custom entry's kind", toTableModel(custom, t, "en").kind, "custom");
expect("catalog entry's kind", toTableModel(catalog, t, "en").kind, "catalog");

assert.deepEqual(
  failures,
  [],
  `${failures.length} of 2 checks failed:\n${failures.join("\n")}`,
);
console.log("tableModel: custom and catalog models are told apart (2 checks)");
