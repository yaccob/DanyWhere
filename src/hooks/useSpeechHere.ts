import { useEffect, useState } from "react";
import { commands, type SpeechHere } from "@/bindings";

/**
 * DanyWhere: whether speech models run on this computer, and if not, why
 * (`get_speech_here`, the user's 172 a): an Intel Mac or an x86_64
 * processor without AVX2 dictates on a server. Null while it isn't known.
 */
export const useSpeechHere = (): SpeechHere | null => {
  const [here, setHere] = useState<SpeechHere | null>(null);
  useEffect(() => {
    let current = true;
    Promise.resolve()
      .then(() => commands.getSpeechHere())
      .then((answer) => {
        if (current) setHere(answer);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, []);
  return here;
};
