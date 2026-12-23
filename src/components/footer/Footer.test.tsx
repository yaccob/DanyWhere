// DanyWhere: the footer in a window without the room for all of it. How wide
// each text is there, only a real layout says
// (`scripts/check-window-fit-in-browser.ts`); here: a text that is cut shows
// whole when the mouse points at it, and one that fits gets no title, which
// a screen reader would read a second time.
import { describe, expect, test } from "bun:test";
import { fireEvent, screen } from "@testing-library/react";
import NoticeChip from "./NoticeChip";
import ProfileInUse from "./ProfileInUse";
import TranscriptionStatus from "./TranscriptionStatus";
import type { Notice } from "@/bindings";
import { withSizes } from "@/test/layout";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { useNoticeStore } from "@/stores/noticeStore";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";

const NOTICES: Notice[] = [
  { code: "RecordingFailed", level: "error", source: "dictation" } as const,
  {
    code: "ServerDidNotTranscribe",
    level: "warning",
    source: "model",
  } as const,
].map((notice) => ({ ...notice, detail: null, cause: "person" }));

const cut = () =>
  withSizes({ "[data-may-cut]": { scrollWidth: 140, clientWidth: 60 } });
const fits = () =>
  withSizes({ "[data-may-cut]": { scrollWidth: 60, clientWidth: 60 } });

/** Each part of the footer, how it comes to show, and its text. */
const PARTS: [string, () => Promise<unknown>, string][] = [
  [
    "the notices",
    async () => {
      useNoticeStore.setState({ notices: NOTICES });
      await renderPage(<NoticeChip />);
    },
    "1 error, 1 warning",
  ],
  [
    "History's work",
    async () => {
      useTranscriptionJobsStore.setState({
        jobs: { 1: { state: "running", percent: 42 } },
      });
      await renderPage(<TranscriptionStatus onShowHistory={() => {}} />);
    },
    "Transcribing, 42%",
  ],
];

describe("the profile in use", () => {
  const PROFILES = [
    { id: "profile_1795300000001", name: "Work" },
    { id: "profile_1795300000002", name: "Private" },
  ];
  const choice = () =>
    screen.getByRole("combobox", { name: "Profile: In Use" });

  test("is chosen in the footer, the defaults first", async () => {
    mockCommand("switchProfile", async () => ok(null) as never);
    await renderPage(<ProfileInUse />, {
      settings: settingsWith({
        profiles: PROFILES,
        activeProfileId: PROFILES[0].id,
      }),
    });
    expect(choice().textContent).toBe("Work");
    await press(choice());
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual(["Defaults", "Work", "Private"]);
    await press(screen.getByRole("option", { name: "Private" }));
    expect(callsOf("switchProfile")).toEqual([[PROFILES[1].id]]);
  });

  test("there is nothing to choose without a profile", async () => {
    await renderPage(<ProfileInUse />);
    expect(document.body.textContent).toBe("");
  });
});

describe("a text of the footer", () => {
  for (const [part, show, text] of PARTS) {
    test(`${part}: cut off, whole when one points at it`, async () => {
      cut();
      await show();
      const button = screen.getByRole("button", { name: text });
      fireEvent.mouseEnter(button);
      expect(button.title).toBe(text);
    });

    test(`${part}: no title while it fits`, async () => {
      cut();
      await show();
      const button = screen.getByRole("button", { name: text });
      fireEvent.mouseEnter(button);
      fits();
      fireEvent.mouseEnter(button);
      expect(button.hasAttribute("title")).toBe(false);
    });
  }
});
