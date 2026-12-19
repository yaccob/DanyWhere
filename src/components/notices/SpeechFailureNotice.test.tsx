// DanyWhere: the notices of a dictation, a file or a model this computer's
// speech helper failed (lib/speechFailure.ts): what happened and what helps
// in the user's language, never the id or the helper's own words.
import { describe, expect, test } from "bun:test";
import { act } from "@testing-library/react";
import type { Notice, NoticeCode } from "@/bindings";
import { useNoticeStore } from "@/stores/noticeStore";
import { switchTestLanguage } from "@/test/i18n";
import { renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { NoticePanel } from "./NoticePanel";

const showToast = async (code: NoticeCode, detail: string | null) => {
  const notice: Notice = {
    code,
    level: "error",
    source: "dictation",
    detail,
    cause: "person",
  };
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [notice], toasts: [notice.source] });
  });
  return visibleText();
};

const MEMORY =
  "There isn't enough free memory for this speech model. Close other apps and try again.";
const KEPT =
  "The recording is kept in History, where you can transcribe it again.";

describe("the notice of a speech model that gave no text", () => {
  test("a dictation: the reason, what helps, and that it is kept", async () => {
    const toast = await showToast("TranscriptionFailed", "too_little_memory");
    expect(toast).toContain("Not Enough Memory");
    expect(toast).toContain(`${MEMORY} ${KEPT}`);
    expect(toast).not.toContain("too_little_memory");
    expect(rawTextIn()).toEqual([]);
  });

  test("a dictation that failed for no reason the user can mend", async () => {
    const toast = await showToast("TranscriptionFailed", "speech_failed");
    expect(toast).toContain("Transcription Failed");
    expect(toast).toContain(`The speech model stopped unexpectedly. ${KEPT}`);
    expect(rawTextIn()).toEqual([]);
  });

  test("a raw error still shows as it is", async () => {
    const toast = await showToast("TranscriptionFailed", "the disk is full");
    expect(toast).toContain("Transcription Failed");
    expect(toast).toContain("the disk is full");
    expect(toast).not.toContain(KEPT);
  });

  test("a file and a model say nothing of a recording", async () => {
    const file = await showToast("FileTranscriptionFailed", "file_damaged");
    expect(file).toContain("Speech Model Damaged");
    expect(file).toContain("Delete the model under Models");
    expect(file).not.toContain(KEPT);
    const model = await showToast("ModelLoadFailed", "speech_failed");
    expect(model).toContain("Failed to Load Model");
    expect(model).toContain("Try again or choose a different one.");
    expect(model).not.toContain("speech_failed");
  });

  test("an instruction also says where the text before it is", async () => {
    const toast = await showToast(
      "InstructionTranscriptionFailed",
      "too_little_memory",
    );
    expect(toast).toContain(MEMORY);
    expect(toast).toContain("The text before it is ready");
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    const toast = await showToast("TranscriptionFailed", "file_damaged");
    expect(toast).toContain("Sprachmodell beschädigt");
    expect(toast).toContain("Die Aufnahme bleibt im Verlauf");
    expect(rawTextIn()).toEqual([]);
  });
});
