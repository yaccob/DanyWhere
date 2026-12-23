// DanyWhere: whether the computer of a component test is a portable Mac.
import { useLaptopAnswer } from "@/hooks/useIsLaptop";
import { mockCommand, ok } from "./bindings-mock";

/** From now on `is_laptop` answers `laptop`, and nobody has asked yet. */
export const setLaptop = (laptop: boolean): void => {
  useLaptopAnswer.setState(useLaptopAnswer.getInitialState(), true);
  mockCommand("isLaptop", async () => ok(laptop));
};
