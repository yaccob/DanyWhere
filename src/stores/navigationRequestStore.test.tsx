// DanyWhere: for a page of its own window `openLocation` refuses requests whenever any open modal
// dialog has not declared `closeOnNavigation`, and closes every yielding
// dialog first when all open modal dialogs declare it.
import React, { useState } from "react";
import { beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import { flushSync } from "react-dom";
import { Dialog } from "@/components/ui/Dialog";
import { selectArea } from "@/lib/navigation";
import { openLocation, useNavigationRequest } from "./navigationRequestStore";
import { press, renderPage } from "@/test/render";
import { expectSame } from "@/test/same";
import { asWindow } from "@/test/windows";

const ABOUT = selectArea("about");
const PROFILES = selectArea("profiles");

const ControlledDialog: React.FC<{
  title: string;
  closeOnNavigation?: boolean;
  dismissible?: boolean;
  onClose?: () => void;
}> = ({ title, closeOnNavigation, dismissible, onClose }) => {
  const [open, setOpen] = useState(true);
  return (
    <Dialog
      open={open}
      title={title}
      closeLabel="Close"
      closeOnNavigation={closeOnNavigation}
      dismissible={dismissible}
      onOpenChange={(next) => {
        if (!next) {
          onClose?.();
          setOpen(false);
        }
      }}
    >
      <p>{title}</p>
    </Dialog>
  );
};

const escape = () =>
  act(async () => {
    fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
  });

// The settings window's own pages: a dialog there holds them up.
beforeEach(() => asWindow("settings"));

describe("openLocation with modal dialogs", () => {
  test("a dialog with closeOnNavigation closes and lets the request through", async () => {
    let closed = 0;
    await renderPage(
      <ControlledDialog
        title="Notice"
        closeOnNavigation
        onClose={() => {
          closed += 1;
        }}
      />,
    );
    expect(screen.queryAllByRole("dialog").length).toBe(1);

    let accepted = false;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(true);
    expect(closed).toBe(1);
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(useNavigationRequest.getState().requested).toEqual(ABOUT);
  });

  test("a dialog without closeOnNavigation blocks the request and stays open", async () => {
    let closed = 0;
    await renderPage(
      <ControlledDialog
        title="Protected"
        onClose={() => {
          closed += 1;
        }}
      />,
    );

    let accepted = true;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(false);
    expect(closed).toBe(0);
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("a non-dismissible dialog never yields even with closeOnNavigation", async () => {
    let closed = 0;
    await renderPage(
      <ControlledDialog
        title="Locked"
        closeOnNavigation
        dismissible={false}
        onClose={() => {
          closed += 1;
        }}
      />,
    );

    let accepted = true;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(false);
    expect(closed).toBe(0);
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("two dialogs with closeOnNavigation both close and let the request through", async () => {
    const closed: string[] = [];
    await renderPage(
      <>
        <ControlledDialog
          title="First"
          closeOnNavigation
          onClose={() => closed.push("first")}
        />
        <ControlledDialog
          title="Second"
          closeOnNavigation
          onClose={() => closed.push("second")}
        />
      </>,
    );
    expect(screen.queryAllByRole("dialog").length).toBe(2);

    let accepted = false;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(true);
    expect(closed).toEqual(["first", "second"]);
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(useNavigationRequest.getState().requested).toEqual(ABOUT);
  });

  for (const order of ["yielding-first", "protected-first"] as const) {
    test(`a protected dialog beside a yielding one (${order}) keeps both open`, async () => {
      const closed: string[] = [];
      const yielding = (
        <ControlledDialog
          title="Yielding"
          closeOnNavigation
          onClose={() => closed.push("yielding")}
        />
      );
      const protectedDialog = (
        <ControlledDialog
          title="Protected"
          onClose={() => closed.push("protected")}
        />
      );
      await renderPage(
        order === "yielding-first" ? (
          <>
            {yielding}
            {protectedDialog}
          </>
        ) : (
          <>
            {protectedDialog}
            {yielding}
          </>
        ),
      );
      expect(screen.queryAllByRole("dialog").length).toBe(2);

      let accepted = true;
      await act(async () => {
        accepted = openLocation(ABOUT);
      });
      expect(accepted).toBe(false);
      expect(closed).toEqual([]);
      expect(screen.queryAllByRole("dialog").length).toBe(2);
      expect(useNavigationRequest.getState().requested).toBeNull();
    });
  }

  test("an unmarked modal dialog beside a yielding one keeps both open", async () => {
    let closed = 0;
    await renderPage(
      <>
        <ControlledDialog
          title="Yielding"
          closeOnNavigation
          onClose={() => {
            closed += 1;
          }}
        />
        <div role="dialog" aria-modal="true">
          <input />
        </div>
      </>,
    );

    let accepted = true;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(false);
    expect(closed).toBe(0);
    expect(screen.queryAllByRole("dialog").length).toBe(2);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("two synchronous openLocation calls close a yielding dialog only once", async () => {
    let closed = 0;
    await renderPage(
      <ControlledDialog
        title="Notice"
        closeOnNavigation
        onClose={() => {
          closed += 1;
        }}
      />,
    );

    let first = false;
    let second = false;
    await act(async () => {
      first = openLocation(ABOUT);
      second = openLocation(PROFILES);
    });
    expect(first).toBe(true);
    expect(second).toBe(true);
    expect(closed).toBe(1);
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(useNavigationRequest.getState().requested).toEqual(PROFILES);
  });

  test("turning closeOnNavigation off protects an already open dialog", async () => {
    let closed = 0;
    const body = <input />;
    const { rerender } = await renderPage(
      <Dialog
        open
        title="Changing"
        closeLabel="Close"
        closeOnNavigation
        onOpenChange={(next) => {
          if (!next) closed += 1;
        }}
      >
        {body}
      </Dialog>,
    );

    rerender(
      <Dialog
        open
        title="Changing"
        closeLabel="Close"
        closeOnNavigation={false}
        onOpenChange={(next) => {
          if (!next) closed += 1;
        }}
      >
        {body}
      </Dialog>,
    );

    let accepted = true;
    await act(async () => {
      accepted = openLocation(ABOUT);
    });
    expect(accepted).toBe(false);
    expect(closed).toBe(0);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("where the window wasn't on the screen, a yielding dialog stays and the page is asked for", async () => {
    let closed = 0;
    await renderPage(
      <ControlledDialog
        title="Notice"
        closeOnNavigation
        onClose={() => {
          closed += 1;
        }}
      />,
    );

    let accepted = false;
    await act(async () => {
      accepted = openLocation(ABOUT, null, false);
    });
    expect(accepted).toBe(true);
    expect(closed).toBe(0);
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    expect(useNavigationRequest.getState().requested).toEqual(ABOUT);

    // Seen by now, it gives way as ever.
    await act(async () => {
      accepted = openLocation(PROFILES);
    });
    expect(accepted).toBe(true);
    expect(closed).toBe(1);
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(useNavigationRequest.getState().requested).toEqual(PROFILES);
  });

  test("where the window wasn't on the screen, a protected dialog beside a yielding one refuses the request", async () => {
    const closed: string[] = [];
    await renderPage(
      <>
        <ControlledDialog
          title="Yielding"
          closeOnNavigation
          onClose={() => closed.push("yielding")}
        />
        <ControlledDialog
          title="Protected"
          onClose={() => closed.push("protected")}
        />
      </>,
    );

    let accepted = true;
    await act(async () => {
      accepted = openLocation(ABOUT, null, false);
    });
    expect(accepted).toBe(false);
    expect(closed).toEqual([]);
    expect(screen.queryAllByRole("dialog").length).toBe(2);
    expect(useNavigationRequest.getState().requested).toBeNull();
  });

  test("a yielding dialog keeps the focus from the page behind, which gets it once the dialog closes", async () => {
    await renderPage(
      <>
        <input aria-label="Behind" />
        <ControlledDialog title="Notice" closeOnNavigation />
      </>,
    );
    const dialog = screen.getByRole("dialog");
    const behind = screen.getByRole("textbox", { name: "Behind" });
    await act(async () => behind.focus());
    expect(dialog.contains(document.activeElement)).toBe(true);
    await press(screen.getByRole("button", { name: "Close" }));
    expectSame(document.activeElement, behind);
  });

  test("Escape closes only the dialog in front", async () => {
    const closed: string[] = [];
    await renderPage(
      <>
        <ControlledDialog
          title="Behind"
          onClose={() => closed.push("behind")}
        />
        <ControlledDialog title="Front" onClose={() => closed.push("front")} />
      </>,
    );
    await escape();
    expect(closed).toEqual(["front"]);
    await escape();
    expect(closed).toEqual(["front", "behind"]);
  });

  // Between two listeners of a person's key press React already takes away
  // what the first one closed. Which dialog hears it first changes with each
  // render: "What's New" stands before the page and may open over its dialog.
  test("Escape closes only the dialog in front where that one hears it first", async () => {
    const closed: string[] = [];
    const Front: React.FC = () => {
      const [open, setOpen] = useState(true);
      return (
        <Dialog
          open={open}
          title="Front"
          closeLabel="Close"
          onOpenChange={() => {
            closed.push("front");
            flushSync(() => setOpen(false));
          }}
        >
          <input />
        </Dialog>
      );
    };
    const windowWith = (front: boolean) => (
      <>
        {front && <Front />}
        <ControlledDialog
          title="Behind"
          onClose={() => closed.push("behind")}
        />
      </>
    );
    const { rerender } = await renderPage(windowWith(false));
    await act(async () => rerender(windowWith(true)));
    expect(
      screen.getAllByRole("dialog").map((dialog) => dialog.textContent),
    ).toEqual(["BehindBehind", "Front"]);

    await escape();
    expect(closed).toEqual(["front"]);
    await escape();
    expect(closed).toEqual(["front", "behind"]);
  });
});
