import React from "react";
import { useTranslation } from "react-i18next";
import type { LocalEngine } from "@/bindings";
import { Radio } from "../../../ui/Radio";
import { useLocalModelStore } from "@/stores/localModelStore";
import { CardLine } from "./SetupCard";

const KEY = "settings.postProcessing.setup.local";

/** Each engine's label; the product names stay as they are. */
const LABEL: Record<LocalEngine, string> = {
  llama_server: `${KEY}.engineLlamaServer`,
  sharplight: `${KEY}.engineSharplight`,
};

/**
 * DanyWhere: which engine runs the model on this computer (sidecar qa
 * 2026-12-01_0914, the user's option c): on a Mac with Apple silicon whose
 * build has both, llama.cpp (the default) or Sharplight (experimental).
 * Shown only where there is more than one to choose from; the backend stops
 * the other engine's server, and the next request starts the chosen one.
 */
export const LocalEngineChoice: React.FC<{ inert?: boolean }> = ({
  inert = false,
}) => {
  const { t } = useTranslation();
  const status = useLocalModelStore((s) => s.status);
  const choose = useLocalModelStore((s) => s.chooseEngine);
  if (!status || status.engines.length < 2) return null;
  const title = t(`${KEY}.engineTitle`);
  return (
    <div className="space-y-1">
      <p className="m-0 text-sm font-semibold text-text">{title}</p>
      <div role="radiogroup" aria-label={title} className="space-y-0.5">
        {status.engines.map((engine) => {
          const checked = status.engine === engine;
          return (
            <button
              key={engine}
              type="button"
              role="radio"
              aria-checked={checked}
              disabled={inert}
              onClick={() => void choose(engine)}
              className="flex w-full cursor-pointer items-center gap-3 rounded-md px-2 py-1.5 text-start transition-colors hover:bg-wash focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary disabled:cursor-not-allowed"
            >
              <Radio checked={checked} />
              <span className="text-sm text-text">{t(LABEL[engine])}</span>
            </button>
          );
        })}
      </div>
      <CardLine tone="quiet">{t(`${KEY}.engineHint`)}</CardLine>
    </div>
  );
};
