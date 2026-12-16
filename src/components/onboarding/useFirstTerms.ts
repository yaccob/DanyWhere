/** DanyWhere: the backend's side of the names exercise (`firstTerms.ts`):
 * what helps a term now, the account's name, and saving the terms. */
import { useEffect, useState } from "react";
import { commands, events, type TermsWay } from "@/bindings";
import { useOnboardingStore } from "./onboardingStore";

/** What the setup may promise for terms now (`get_first_terms_way`), asked
 * when the step opens and again when the place of a dictation changes (a
 * sign-in, the server reached); `null` until it answered. */
export const useTermsWay = (): TermsWay | null => {
  const [way, setWay] = useState<TermsWay | null>(null);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    const unlisten = events.dictationPlaceChanged.listen(() =>
      setAsked((n) => n + 1),
    );
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);
  useEffect(() => {
    let current = true;
    void commands
      .getFirstTermsWay()
      .then((answer) => {
        if (current) setWay(answer ?? null);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [asked]);
  return way;
};

/** The account's name as the setup suggests it, asked once the exercise
 * shows (`active`); `null` without one. It stays in the window until the
 * person presses it. */
export const useAccountName = (active: boolean): string | null => {
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    if (!active) return;
    let current = true;
    void commands
      .getAccountNameSuggestion()
      .then((answer) => {
        if (current) setName(answer ?? null);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [active]);
  return name;
};

let saving: Promise<void> = Promise.resolve();

/** The setup's terms become `next`: kept in the setup's progress at once,
 * and put into the defaults' word list one save after the other, each
 * with the terms the last one put there (`save_first_terms`), so quitting
 * in the middle loses nothing and adds nothing twice. Nothing is written
 * in a preview. */
export const setSetupTerms = (next: string[]): Promise<void> => {
  const store = useOnboardingStore.getState();
  store.set({ terms: next });
  if (store.preview) return Promise.resolve();
  saving = saving
    .then(async () => {
      const { terms, termsOurs } = useOnboardingStore.getState();
      const answer = await commands.saveFirstTerms(termsOurs, terms);
      if (answer?.status === "ok") {
        useOnboardingStore.getState().set({ termsOurs: answer.data });
      }
    })
    .catch(() => {});
  return saving;
};
