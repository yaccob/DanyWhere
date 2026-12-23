// DanyWhere: whether this is a portable Mac is asked once per window, since
// the command starts a program and the answer stays the same while the app
// runs. A page opened later has the answer from its first look on, so no row
// and no count appears late.
import { describe, expect, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { callsOf, err, mockCommand } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import type { OSType } from "@/lib/utils/keyboard";
import { useIsLaptop } from "./useIsLaptop";

/** What a page that asks saw, look by look. */
const page = async (os: OSType, pages = 1): Promise<boolean[][]> => {
  const looks: boolean[][] = Array.from({ length: pages }, () => []);
  const Page = ({ at }: { at: number }) => {
    looks[at].push(useIsLaptop(os));
    return null;
  };
  cleanup();
  render(
    <>
      {looks.map((_, at) => (
        <Page key={at} at={at} />
      ))}
    </>,
  );
  await act(async () => {});
  return looks;
};
const last = (looks: boolean[]) => looks[looks.length - 1];

describe("whether this is a portable Mac", () => {
  test("the sidebar and a page beside it ask once and hear the same", async () => {
    setLaptop(true);
    const looks = await page("macos", 3);
    expect(looks.map(last)).toEqual([true, true, true]);
    expect(callsOf("isLaptop").length).toBe(1);
  });

  test("a page opened later knows it at its first look", async () => {
    for (const laptop of [true, false]) {
      setLaptop(laptop);
      await page("macos");
      mockCommand("isLaptop", () => new Promise(() => {}));
      const [seen] = await page("macos");
      expect(new Set(seen)).toEqual(new Set([laptop]));
    }
    expect(callsOf("isLaptop").length).toBe(2);
  });

  test("a check that failed is asked again by the next page", async () => {
    mockCommand("isLaptop", async () => err("pmset is missing"));
    expect(last((await page("macos"))[0])).toBe(false);
    mockCommand("isLaptop", async () => {
      throw new Error("no answer");
    });
    expect(last((await page("macos"))[0])).toBe(false);
    mockCommand("isLaptop", async () => ({ status: "ok", data: true }));
    expect(last((await page("macos"))[0])).toBe(true);
    expect(callsOf("isLaptop").length).toBe(3);
  });

  test("no other system is asked, whatever a Mac said", async () => {
    setLaptop(true);
    await page("macos");
    for (const os of ["windows", "linux", "unknown"] as const)
      expect((await page(os))[0].every((seen) => !seen)).toBe(true);
    expect(callsOf("isLaptop").length).toBe(1);
  });
});
