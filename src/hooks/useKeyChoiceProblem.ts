import { useEffect, useState } from "react";
import { commands, type KeyChoiceProblem } from "@/bindings";

/**
 * DanyWhere: what can't work about the keys a field holds now
 * (`check_key_choice`, `danywhere_core::key_choice`), so the field says it
 * before anybody presses them: another program has them, say. Asked again
 * when the keys change; not while `asking` is off.
 */
export const useKeyChoiceProblem = (
  bindingId: string,
  combination: string | undefined,
  asking = true,
): KeyChoiceProblem | null => {
  const [problem, setProblem] = useState<KeyChoiceProblem | null>(null);
  useEffect(() => {
    if (!asking || !combination?.trim()) {
      setProblem(null);
      return;
    }
    let current = true;
    commands
      .checkKeyChoice(bindingId, combination)
      .then((found) => {
        if (current) setProblem(found ?? null);
      })
      .catch((error) => console.error("Couldn't check the keys:", error));
    return () => {
      current = false;
    };
  }, [bindingId, combination, asking]);
  return problem;
};

/**
 * DanyWhere: the entries of a start or hold list whose keys the system's
 * shortcuts refuse, by id and why: another program has them
 * (`taken_elsewhere`, which only Linux says) or they can't be registered
 * for another reason (`cannot_be_registered`); asked only where the system
 * can say so (`ask`: the system's shortcuts listen, on Linux and on macOS
 * without Accessibility).
 */
export type SystemRefusal = "taken_elsewhere" | "cannot_be_registered";

export const useTakenElsewhere = (
  prefix: "start_key" | "hold_key",
  entries: readonly { id: string; shortcut: string }[],
  ask: boolean,
): ReadonlyMap<string, SystemRefusal> => {
  const [taken, setTaken] = useState<ReadonlyMap<string, SystemRefusal>>(
    new Map(),
  );
  const key = entries.map((entry) => `${entry.id}=${entry.shortcut}`).join();
  useEffect(() => {
    if (!ask) {
      setTaken(new Map());
      return;
    }
    let current = true;
    Promise.all(
      entries
        .filter((entry) => entry.shortcut.trim() !== "")
        .map(async (entry) => {
          const problem = await commands
            .checkKeyChoice(`${prefix}:${entry.id}`, entry.shortcut)
            .catch(() => null);
          return problem === "taken_elsewhere" ||
            problem === "cannot_be_registered"
            ? ([entry.id, problem] as const)
            : null;
        }),
    ).then((found) => {
      if (current) {
        setTaken(
          new Map(
            found.filter(
              (item): item is readonly [string, SystemRefusal] => item !== null,
            ),
          ),
        );
      }
    });
    return () => {
      current = false;
    };
    // `key` stands for the entries' ids and keys: a new array with the same
    // ones asks nothing again.
  }, [key, ask, prefix]);
  return taken;
};
