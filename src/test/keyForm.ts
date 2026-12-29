// The form of a key on the page "Workflow" (`KeyForm`), as tests of it ask:
// what its actions say together, and one chosen in the place of all of them,
// which is what a new key's form proposes and a person changes.
import { screen, within } from "@testing-library/react";
import { mockCommand } from "./bindings-mock";
import { press, settle } from "./render";

/** The two names of the list where a key leads: a tap's, and any other's. */
export const LEADS = /^(Leads to|Then it leads to)$/;
export const ADD_ACTION = "Add an action";
/** What the actions of a key are called that only leads on. */
export const ONLY_LEADS = "only switch to another state";

/** The actions of the half of a tap one clicked, else of its press; where the
 * key isn't tapped, all of them. */
export const actionsPart = (half?: "press" | "release"): HTMLElement => {
  const parts = screen.getAllByTestId("box-steps");
  return (
    (half
      ? parts.find((part) => part.dataset.half === half)
      : parts.find((part) => part.hasAttribute("aria-current"))) ?? parts[0]
  );
};
export const inActions = (half?: "press" | "release") =>
  within(actionsPart(half));

/** Adds the action "press a key", from the list `adding`, and says which: none
 * is proposed. */
export const addSentKey = async (
  half?: "press" | "release",
  adding = inActions(half).getByRole("combobox", { name: ADD_ACTION }),
) => {
  mockCommand("appendKeyOptions", async () => ["enter", "tab"]);
  await press(adding);
  await press(screen.getByRole("option", { name: "press a key" }));
  await settle();
  const row = screen.getByTestId("action-lacks").closest("li")!;
  await press(within(row).getByRole("combobox"));
  await press(screen.getAllByRole("option")[0]);
  await settle();
};

/** The actions as one line. */
export const doesNow = (half?: "press" | "release"): string =>
  [...actionsPart(half).querySelectorAll("li")]
    .map((row) =>
      [...row.querySelectorAll(":scope > div:first-child > button > span")]
        .map((line) => line.textContent!.replace(/^• /, ""))
        .join(" "),
    )
    .join(", ") || ONLY_LEADS;

const labelOf = (option: Element) =>
  document.getElementById(`${option.id}-label`)!.textContent!;

/** Takes every action away, by the first one's ×, with which the others go. */
export const clearActions = async (
  click: (at: HTMLElement) => Promise<void> = press,
) => {
  for (;;) {
    const [first] =
      actionsPart().querySelectorAll<HTMLElement>("[data-removes]");
    if (!first) return;
    await click(first);
  }
};

/** Has the new key do `does` and nothing else. */
export const chooseDoes = async (
  does: string,
  click: (at: HTMLElement) => Promise<void> = press,
) => {
  if (doesNow() === does) return;
  await clearActions(click);
  if (ONLY_LEADS.startsWith(does)) return;
  await click(inActions().getByRole("combobox", { name: ADD_ACTION }));
  await click(
    screen.getAllByRole("option").find((one) => labelOf(one) === does)!,
  );
};

/** All that the new key could do, only leading on among it. */
export const allDoes = async (): Promise<string[]> => {
  await clearActions();
  const list = inActions().getByRole("combobox", { name: ADD_ACTION });
  await press(list);
  const all = screen
    .getAllByRole("option")
    .filter((one) => one.getAttribute("aria-disabled") !== "true")
    .map(labelOf);
  await press(list);
  return [...all, ONLY_LEADS];
};

/** What the open field says beside what would go with its key. */
export const fieldWithoutRemoval = (): string => {
  const field = screen.getByTestId("workflow-field").cloneNode(true) as Element;
  field.querySelector("[data-testid=removal-goes-along]")?.remove();
  return field.textContent!;
};
