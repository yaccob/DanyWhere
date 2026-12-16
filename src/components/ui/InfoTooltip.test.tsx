// The info button explains a setting on every way it can be pressed: by the
// mouse, by Enter and Space, and by assistive technology, whose press
// (VoiceOver's, AXPress, UI Automation's Invoke) reaches the page as a bare
// `click` with `detail` 0, without a pointer and without focus.
import { describe, expect, test } from "bun:test";
import React, { useState } from "react";
import { act, fireEvent, screen } from "@testing-library/react";
import { renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { Dialog } from "./Dialog";
import { InfoTooltip } from "./InfoTooltip";
import { SettingContainer } from "./SettingContainer";
import { SettingsGroup } from "./SettingsGroup";
import { ToggleSwitch } from "./ToggleSwitch";

const WHEN = "Post-processes a dictation when you end it that way.";

/** A press as assistive technology makes it: a click with no pointer
 * behind it (`detail` 0), and the focus left where it was. */
const assistivePress = async (element: Element) => {
  await act(async () => {
    fireEvent.click(element, { detail: 0 });
  });
  await settle();
};

const key = async (element: Element, name: string) => {
  await act(async () => {
    fireEvent.keyDown(element, {
      key: name,
      code: name === " " ? "Space" : name,
    });
    fireEvent.keyUp(element, {
      key: name,
      code: name === " " ? "Space" : name,
    });
  });
  await settle();
};

/** The texts that show now, each as it reads. */
const shownTexts = () =>
  screen.queryAllByRole("tooltip").map((tip) => tip.textContent ?? "");

const infoButton = (name: string) => screen.getByRole("button", { name });

describe("the info button", () => {
  test("opens its text on a press without pointer and without focus", async () => {
    await renderPage(
      <SettingsGroup title="When" titleAction={<InfoTooltip text={WHEN} />}>
        <div />
      </SettingsGroup>,
    );
    const before = document.activeElement;
    const button = infoButton("More information When");

    await assistivePress(button);

    expect(shownTexts()).toEqual([WHEN]);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    const described = button.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toBe(WHEN);
    // It never takes the focus.
    expectSame(document.activeElement, before);
  });

  test("closes it again on a second press", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    const button = infoButton("More information");

    await assistivePress(button);
    await assistivePress(button);

    expect(shownTexts()).toEqual([]);
    expect(button.getAttribute("aria-expanded")).toBe("false");
  });

  test("stays open until the person closes it", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    await assistivePress(infoButton("More information"));

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 600));
    });

    expect(shownTexts()).toEqual([WHEN]);
  });

  test("opens and closes on Enter", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    const button = infoButton("More information");
    // The keyboard's focus shows the text by itself; Escape hides it.
    act(() => button.focus());
    expect(shownTexts()).toEqual([WHEN]);
    await key(button, "Escape");
    expect(shownTexts()).toEqual([]);

    await key(button, "Enter");
    expect(shownTexts()).toEqual([WHEN]);

    await key(button, "Enter");
    expect(shownTexts()).toEqual([]);
  });

  test("opens and closes on Space", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    const button = infoButton("More information");
    // The keyboard's focus shows the text by itself; Escape hides it.
    act(() => button.focus());
    expect(shownTexts()).toEqual([WHEN]);
    await key(button, "Escape");
    expect(shownTexts()).toEqual([]);

    await key(button, " ");
    expect(shownTexts()).toEqual([WHEN]);

    await key(button, " ");
    expect(shownTexts()).toEqual([]);
  });

  test("Escape closes the text and leaves the dialog around it open", async () => {
    const closes: boolean[] = [];
    const InDialog = () => {
      const [open, setOpen] = useState(true);
      return (
        <Dialog
          open={open}
          title="Settings"
          closeLabel="Close"
          onOpenChange={(next) => {
            closes.push(next);
            setOpen(next);
          }}
        >
          <SettingContainer title="When" description={WHEN}>
            <input aria-label="Field" />
          </SettingContainer>
        </Dialog>
      );
    };
    await renderPage(<InDialog />);
    const field = screen.getByRole("textbox", { name: "Field" });
    act(() => field.focus());

    await assistivePress(infoButton("More information When"));
    expect(shownTexts()).toEqual([WHEN]);
    await key(field, "Escape");

    expect(shownTexts()).toEqual([]);
    expect(closes).toEqual([]);
    expect(screen.queryAllByRole("dialog")).toHaveLength(1);
    expectSame(document.activeElement, field);

    // The next Escape is the dialog's again.
    await key(field, "Escape");
    expect(closes).toEqual([false]);
  });

  test("works beside a setting that is disabled", async () => {
    await renderPage(
      <ToggleSwitch
        checked={false}
        onChange={() => {}}
        disabled
        label="Autostart"
        description="Starts DanyWhere with the computer."
      />,
    );

    await assistivePress(infoButton("More information Autostart"));

    expect(shownTexts()).toEqual(["Starts DanyWhere with the computer."]);
  });

  test("shows one text at a time", async () => {
    await renderPage(
      <>
        <SettingContainer title="First" description="The first text.">
          <div />
        </SettingContainer>
        <SettingContainer title="Second" description="The second text.">
          <div />
        </SettingContainer>
      </>,
    );

    await assistivePress(infoButton("More information First"));
    await assistivePress(infoButton("More information Second"));

    expect(shownTexts()).toEqual(["The second text."]);
    expect(
      infoButton("More information First").getAttribute("aria-expanded"),
    ).toBe("false");
  });

  test("a screen reader hears the text on arrival, before any press", async () => {
    await renderPage(
      <SettingContainer title="When" description={WHEN}>
        <div />
      </SettingContainer>,
    );
    const button = infoButton("More information When");

    const described = button.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toBe(WHEN);
    // It's no text on the screen yet.
    expect(shownTexts()).toEqual([]);
  });

  test("goes when the focus goes on to something else", async () => {
    await renderPage(
      <>
        <InfoTooltip text={WHEN} />
        <input aria-label="Next" />
      </>,
    );
    const button = infoButton("More information");
    act(() => button.focus());
    await key(button, "Enter");
    expect(shownTexts()).toEqual([WHEN]);

    act(() => screen.getByRole("textbox", { name: "Next" }).focus());
    await settle();

    expect(shownTexts()).toEqual([]);
  });
});

describe("the mouse", () => {
  test("shows the text after the same delay, and hides it on leaving", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    const button = infoButton("More information");
    const anchor = button.parentElement as HTMLElement;
    // Right after another text was hidden the next shows at once; this is
    // the first one under the pointer.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 650));
    });

    await act(async () => {
      fireEvent.pointerEnter(anchor, { pointerType: "mouse" });
    });
    expect(shownTexts()).toEqual([]);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 420));
    });
    expect(shownTexts()).toEqual([WHEN]);

    await act(async () => {
      fireEvent.pointerLeave(anchor, { pointerType: "mouse" });
    });
    expect(shownTexts()).toEqual([]);
  });

  test("a click shows the text at once and doesn't close it", async () => {
    await renderPage(<InfoTooltip text={WHEN} />);
    const button = infoButton("More information");

    await act(async () => {
      fireEvent.pointerDown(button, { pointerType: "mouse" });
      fireEvent.click(button, { detail: 1 });
    });
    await settle();

    expect(shownTexts()).toEqual([WHEN]);
  });
});
