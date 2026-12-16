// DanyWhere: the box "Send Collected Context" of each end, hold and
// instruction shortcut, beside "Send Context": whether the texts of the
// Collected Context go along with a dictation that ends this way
// (`EndKey::send_collected_context`). It is shown, greyed out and saved as
// "Send Context" is, and independently of it; its hint says that it counts
// only when the dictation is post-processed, and only for the context. A new shortcut has it on.
import { describe, expect, mock, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { EndKey } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { EndKeysEditor, type EndKeysKind } from "./EndKeysEditor";
import { EndKeysSettings } from "./EndKeysSettings";
import { callsOf } from "@/test/bindings-mock";
import { endKey, settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { expectSame } from "@/test/same";

const SEND_COLLECTED = "Send Pieces";
const SEND_CONTEXT = "Send Context";
// The box sends the context; the text pieces go in with the next dictation.
const HINT =
  "Your context pieces go along. It counts only when the dictation is post-processed. Text pieces go in with the next dictation, ticked or not.";

const KINDS: EndKeysKind[] = ["end", "hold", "instruction"];

const box = (name: string) =>
  screen.getByRole("checkbox", { name }) as HTMLInputElement;

const openFirstRow = () =>
  press(document.querySelectorAll("li button[aria-expanded]")[0]);

/** The editor of one list with `entry`, and the lists it hands on. */
const renderEditor = async (
  kind: EndKeysKind,
  entry: EndKey,
  disabled = false,
) => {
  const changes: EndKey[][] = [];
  const onChange = mock((next: EndKey[]) => {
    changes.push(next);
  });
  await renderPage(
    <EndKeysEditor
      value={[entry]}
      onChange={onChange}
      kind={kind}
      removable={true}
      disabled={disabled}
    />,
    {
      settings: settingsWith({
        defaults: { post_process_mode: "with_instruction_key" },
      }),
      scope: DEFAULTS_SCOPE,
    },
  );
  await openFirstRow();
  return changes;
};

describe("Send Collected Context on each kind of shortcut", () => {
  for (const kind of KINDS) {
    test(`${kind}: shown beside Send Context, with its hint`, async () => {
      await renderEditor(kind, endKey(`${kind}_1795307930035`, "ctrl+alt+l"));
      const collected = box(SEND_COLLECTED);
      const context = box(SEND_CONTEXT);
      expect(collected.checked).toBe(true);
      expect(collected.disabled).toBe(false);
      expect(collected.closest("label")?.getAttribute("title")).toBe(HINT);
      // Beside it: the same row of boxes.
      expectSame(
        collected.closest("label")?.parentElement,
        context.closest("label")?.parentElement ?? null,
      );
      expect(rawTextIn()).toEqual([]);
    });

    test(`${kind}: greyed out where Send Context is`, async () => {
      await renderEditor(
        kind,
        endKey(`${kind}_1795307930035`, "ctrl+alt+l"),
        true,
      );
      expect(box(SEND_CONTEXT).disabled).toBe(true);
      expect(box(SEND_COLLECTED).disabled).toBe(true);
    });

    for (const sendContext of [false, true]) {
      for (const sendCollected of [false, true]) {
        test(`${kind}: Send Context ${sendContext}, Send Collected Context ${sendCollected}, each changed alone`, async () => {
          const entry = endKey(`${kind}_1795307930035`, "ctrl+alt+l", {
            send_context: sendContext,
            send_collected_context: sendCollected,
          });
          const changes = await renderEditor(kind, entry);
          expect(box(SEND_CONTEXT).checked).toBe(sendContext);
          expect(box(SEND_COLLECTED).checked).toBe(sendCollected);

          await press(box(SEND_COLLECTED));
          expect(changes[changes.length - 1]).toEqual([
            { ...entry, send_collected_context: !sendCollected },
          ]);
          await press(box(SEND_CONTEXT));
          expect(changes[changes.length - 1]).toEqual([
            { ...entry, send_context: !sendContext },
          ]);
        });
      }
    }
  }
});

describe("stored and added", () => {
  test("unticked on the page, the end shortcut is stored without it", async () => {
    const plain = endKey("end_1795307930035", "ctrl+space");
    await renderPage(<EndKeysSettings />, {
      settings: settingsWith({ defaults: { end_keys: [plain] } }),
      scope: DEFAULTS_SCOPE,
      acceptWrites: true,
    });
    await openFirstRow();
    await press(box(SEND_COLLECTED));
    const calls = callsOf("setProfileValue");
    const [scope, field, value] = calls[calls.length - 1];
    expect(scope).toEqual(DEFAULTS_SCOPE);
    expect(field).toBe("end_keys");
    expect(value).toEqual([{ ...plain, send_collected_context: false }]);
  });

  test("a new end shortcut has it on", async () => {
    const plain = endKey("end_1795307930035", "ctrl+space");
    await renderPage(<EndKeysSettings />, {
      settings: settingsWith({ defaults: { end_keys: [plain] } }),
      scope: DEFAULTS_SCOPE,
      acceptWrites: true,
    });
    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    await pressKeys("ControlLeft", "KeyE");
    const calls = callsOf("setProfileValue");
    const stored = calls[calls.length - 1][2] as unknown as EndKey[];
    expect(stored).toHaveLength(2);
    expect(stored[1].send_collected_context).toBe(true);
    expect(stored[1].send_context).toBe(false);
  });
});
