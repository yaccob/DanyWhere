import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import type { ModelInfo } from "@/bindings";
import { isLegacyModel, toTableModel } from "./tableModel";

// A Whisper .bin from before the catalog, as the backend lists it: no
// download address, run from the models dir while its file is there.
const legacy: ModelInfo = {
  id: "small",
  name: "Whisper Small",
  description: "Fast and fairly accurate.",
  filename: "ggml-small.bin",
  source: "Legacy",
  size_mb: 465,
  is_downloaded: true,
  is_downloading: false,
  partial_size: 0,
  accuracy_score: 0.6,
  speed_score: 0.85,
  supports_translation: true,
  is_recommended: false,
  supported_languages: ["en", "de"],
  supports_language_selection: true,
  is_custom: false,
  supports_streaming: false,
  supports_language_detection: true,
  supports_vocabulary: true,
};
const custom: ModelInfo = {
  ...legacy,
  id: "my-model",
  filename: "my-model.bin",
  source: "Local",
  is_custom: true,
};
const catalog: ModelInfo = {
  ...legacy,
  id: "someone/whisper-x-gguf/whisper-x.gguf",
  filename: "whisper-x.gguf",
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
expect("legacy entry is legacy", isLegacyModel(legacy), true);
expect("legacy entry's kind", toTableModel(legacy, t).kind, "legacy");
expect("custom entry is legacy", isLegacyModel(custom), false);
expect("custom entry's kind", toTableModel(custom, t).kind, "custom");
expect("catalog entry is legacy", isLegacyModel(catalog), false);
expect("catalog entry's kind", toTableModel(catalog, t).kind, "catalog");

assert.deepEqual(
  failures,
  [],
  `${failures.length} of 6 checks failed:\n${failures.join("\n")}`,
);
console.log(
  "tableModel: legacy, custom and catalog models are told apart (6 checks)",
);
