// DanyWhere: one History entry (moved here from `HistorySettings.tsx`).
// V5 of the sidecar's qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md:
// a line with the time, the app (or the transcribed file), one line of the
// shown version's text, its badges, a play button and the copy button; the
// star, ✨, transcribing again and deleting show on hover or keyboard focus.
// A click on the line opens the entry in place to its full view, a click on
// its head closes it again: the window line, the text box to correct it, the
// versions, what made the version, the spoken instruction, what left this
// computer, the context and every action; the same lines for every entry,
// also while a version is edited (V1, V2, V5 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md). The players show their
// slider only while they play.
//
// In a wide window (`beside`) the open entry stands beside the list instead:
// its line stays a line of the list, and its actions and its full view are
// placed over the free half of the page (`HistorySettings.tsx`). They stay
// the row's children all the same, so a window dragged from one form to the
// other only moves them: a correction being typed, the caret, a recording
// that plays go on, and Tab leads from the row into its entry in both.
import React, {
  memo,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  Check,
  ChevronRight,
  Cloud,
  CloudUpload,
  Copy,
  FileAudio,
  Laptop,
  Mic,
  Paperclip,
  Play,
  RotateCcw,
  Sparkles,
  Star,
  Trash2,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useOsType } from "../../../hooks/useOsType";
import { notify } from "@/stores/noticeStore";
import { useModelStore } from "@/stores/modelStore";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import type { CopyOutcome } from "@/lib/clipboard";
import type {
  HistoryEntry,
  Result,
  SaveVersionMode,
  VersionName,
  StepProfile,
} from "@/bindings";
import type { ActiveJobStatus } from "@/stores/transcriptionJobsStore";
import { formatDateTime } from "@/utils/dateFormat";
import { AudioPlayer } from "../../ui/AudioPlayer";
import { Button } from "../../ui/Button";
import {
  retranscribeMode,
  retranscribeTitleKey,
  type PostProcessAvailability,
  type ReprocessMode,
} from "./postProcessEntry";
// DanyWhere: the window a dictation was made in, and its context.
import {
  EntryContextInfo,
  type ShowApp,
  type ShowWindow,
} from "../dictation-context/EntryContext";
import { EntryPlaceLine } from "./EntryPlaceLine";
import { matchRanges, type TextMatcher } from "./historySearch";
import { Highlighted } from "../../ui/Highlighted";
// DanyWhere: the text in a box that scrolls and can be resized.
import { HistoryTextBox } from "./HistoryTextBox";
import { SpokenInstructionLine } from "./SpokenInstructionLine";
import { TextPartsLine } from "./TextPartsLine";
import { MadeWithLine } from "./MadeWithLine";
import { FailedStepLine } from "./FailedStepView";
// DanyWhere (V2, V7): what of the entry left this computer.
import { SentLine } from "./SentLine";
import { computePlace, placed, transcriptStep } from "./computePlace";
import {
  cloudTooltip,
  providerLabel,
  sentSummary,
  wentOutAsContext,
} from "./sent";
import { InstructionField } from "./InstructionField";
// DanyWhere: what the user has under way in the entry; the page keeps it.
import type { EntryWork, EntryWorks } from "./entryWork";
import type { FieldDictation } from "./fieldDictation";
import {
  missingButton,
  missingText as missingTextOf,
  serverMissingOf,
} from "./serverMissing";
import { openLocation } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";
// DanyWhere: the star's tooltip says it keeps the recording.
import { keepRecordingTooltip } from "./keepRecording";
// DanyWhere: the versions of an entry: what shows, the track, ✨.
import { PostProcessButton } from "./PostProcessButton";
// DanyWhere (H6, strand E2): the wand's menu with every prompt by name.
import type { PromptMenuItem } from "./promptMenu";
import type { AppProfileOffer } from "./appProfile";
import { profileDisplayName } from "@/lib/utils/profiles";
import { VersionTrack } from "./VersionTrack";
import {
  defaultSaveMode,
  hasText,
  isSaveShortcut,
  matchingVersions,
  nameVersion,
  placeOf,
  modelName,
  saveModes,
  shownVersion,
  topIndex,
  versionText,
} from "./versions";
// DanyWhere (V5): the compact row and the days.
import {
  earlierContextCount,
  rowBadges,
  rowSnippet,
  rowSource,
  type RowBadge,
} from "./historyRow";
import { timeOfDay } from "./historyDays";

export const IconButton: React.FC<{
  onClick: (event: React.MouseEvent<HTMLButtonElement>) => void;
  title: string;
  /** The name a screen reader reads, one short line; `title` when that is
   * one already. A button that shows only an icon has no other. */
  label?: string;
  /** For a button that switches something on and off: whether it is on. */
  pressed?: boolean;
  disabled?: boolean;
  /** Greyed out and inert like `disabled`, but still shows its tooltip,
   * which says why. */
  unavailable?: boolean;
  active?: boolean;
  children: React.ReactNode;
}> = ({
  onClick,
  title,
  label,
  pressed,
  disabled,
  unavailable,
  active,
  children,
}) => (
  <button
    type="button"
    onClick={unavailable ? undefined : onClick}
    disabled={disabled}
    aria-label={label ?? title}
    aria-pressed={pressed}
    aria-disabled={unavailable || undefined}
    className={`p-1.5 rounded-md flex items-center justify-center transition-colors disabled:cursor-not-allowed disabled:text-text/20 ${
      unavailable
        ? "cursor-not-allowed text-text/20"
        : active
          ? "cursor-pointer text-logo-primary hover:text-logo-primary"
          : "cursor-pointer text-ink-3 hover:text-logo-primary"
    }`}
    title={title}
  >
    {children}
  </button>
);

// The pulse of an entry's text while it's being transcribed.
export const TRANSCRIBE_PULSE = {
  animation: "transcribe-pulse 3s ease-in-out infinite",
};

export const TranscribePulseKeyframes: React.FC = () => (
  <style>{`
    @keyframes transcribe-pulse {
      0%, 100% { color: var(--color-ink-3); }
      50% { color: var(--color-text); }
    }
  `}</style>
);

// What a click on the line leaves to the control it hit, instead of
// opening or closing the entry.
const INTERACTIVE =
  "button, a, input, textarea, select, audio, [role='menu'], [role='menuitem'], [role='separator']";

const BADGE_ICON = 13;

/** The badges of a closed entry's row (`rowBadges`), each an icon named by
 * its tooltip. An open entry says all of it in full (what made the version,
 * the spoken instruction, what was sent, the context, the star button), so
 * it has none. `sent`: the tooltip of the cloud, when the entry's content
 * left this computer (V7). */
const RowBadges: React.FC<{
  entry: HistoryEntry;
  shown: number;
  sent: string | null;
  /** Beside an entry the list is too narrow for them and the row's
   * actions, which take their place on hover and on keyboard focus. */
  giveWay?: boolean;
}> = ({ entry, shown, sent, giveWay = false }) => {
  const { t } = useTranslation();
  const badges = rowBadges(entry, shown, sent !== null);
  if (badges.length === 0) return null;

  const label = (badge: RowBadge): string => {
    switch (badge) {
      case "post_processed":
        return t("settings.history.versions.step.ai");
      case "spoken_instruction": {
        const text = entry.spoken_instruction?.trim();
        return `${t("settings.history.spokenInstruction.label")} ${
          text || t("settings.history.spokenInstruction.nothingHeard")
        }`;
      }
      case "context": {
        const earlier = earlierContextCount(entry);
        const app = entry.selection?.app_name?.trim();
        return [
          earlier > 0
            ? t("settings.history.contextUsed", { count: earlier })
            : null,
          entry.selection
            ? app
              ? t("settings.history.selection.inApp", { app })
              : t("settings.history.selection.title")
            : null,
        ]
          .filter((line) => line !== null)
          .join("\n");
      }
      case "sent":
        return sent ?? "";
      case "saved":
        return t("settings.history.keepRecording.keptLabel");
    }
  };

  const icon = (badge: RowBadge): React.ReactNode => {
    switch (badge) {
      case "post_processed":
        return <Sparkles width={BADGE_ICON} height={BADGE_ICON} />;
      case "spoken_instruction":
        return <Mic width={BADGE_ICON} height={BADGE_ICON} />;
      case "context":
        return <Paperclip width={BADGE_ICON} height={BADGE_ICON} />;
      case "sent":
        return <CloudUpload width={BADGE_ICON} height={BADGE_ICON} />;
      case "saved":
        return (
          <Star width={BADGE_ICON} height={BADGE_ICON} fill="currentColor" />
        );
    }
  };

  return (
    <span
      className={`flex shrink-0 items-center gap-1.5 ${
        giveWay
          ? "group-hover/row:hidden group-has-[:focus-visible]/row:hidden group-has-[[aria-expanded=true]]/row:hidden"
          : ""
      }`}
    >
      {badges.map((badge) => (
        <span
          key={badge}
          role="img"
          aria-label={label(badge)}
          title={label(badge)}
          className={`flex items-center ${
            badge === "post_processed" || badge === "saved"
              ? "text-logo-primary"
              : "text-ink-3"
          } ${
            // On hover the star button takes over from the star badge.
            badge === "saved"
              ? "group-hover/row:hidden group-has-[:focus-visible]/row:hidden"
              : ""
          }`}
        >
          {icon(badge)}
        </span>
      ))}
    </span>
  );
};

export interface HistoryEntryItemProps {
  entry: HistoryEntry;
  // DanyWhere: the first entry of the list shown, whose text box has a
  // height of its own.
  newest: boolean;
  // DanyWhere (V5): whether the entry shows in full; a click on its line
  // toggles it, ✨ "With an Instruction …" opens it for its field.
  expanded: boolean;
  onOpenChange: (id: number, open: boolean) => void;
  // DanyWhere: the full view stands beside the list, whose rows stay lines
  // and choose the entry shown there.
  beside?: boolean;
  // DanyWhere: the user works in the entry's full view.
  onWorkIn?: (id: number) => void;
  // DanyWhere: what is being typed into the page's entries, and the
  // dictation into an instruction of theirs (`useEntryWorks`).
  works: EntryWorks;
  dictation: FieldDictation;
  // DanyWhere: shows the History of one window, or of one app.
  onShowWindow: ShowWindow;
  onShowApp: ShowApp;
  // DanyWhere: chooses a profile in History's choice "Profile", from the
  // line "How this version was made"; with the entry's time.
  onShowProfile?: (profile: StepProfile, at: number) => void;
  // DanyWhere: what the search highlights in the text; in the app of the
  // window line; and in the line's title and the file name.
  highlight: TextMatcher | null;
  appHighlight: TextMatcher | null;
  titleHighlight: TextMatcher | null;
  job?: ActiveJobStatus;
  onToggleSaved: (id: number) => void;
  // DanyWhere: a copy refused for a restart says so itself.
  onCopyText: (text: string) => Promise<CopyOutcome>;
  getAudioUrl: (fileName: string) => Promise<string | null>;
  deleteAudio: (id: number) => Promise<void>;
  // DanyWhere: the entry turned out to be deleted already.
  onGone: (id: number) => void;
  postProcess: PostProcessAvailability;
  // DanyWhere: `version` is the version a post-processing starts from
  // (null: the top); `promptIds` the prompts to run instead of the active
  // ones (null), from the wand's menu; `useInstruction` false: without the
  // entry's spoken instruction (the wand's menu); `instruction` one typed
  // for this post-processing, which runs instead of it.
  reprocess: (
    id: number,
    mode: ReprocessMode,
    version: VersionName | null,
    promptIds: string[] | null,
    useInstruction: boolean,
    instruction?: string | null,
  ) => Promise<void>;
  // DanyWhere (H6): the wand's menu.
  promptItems: PromptMenuItem[];
  promptMenuUsable: boolean;
  // DanyWhere: the wand's item with the profile the entry's application
  // has today (`appProfileOffer`; `null`: none), and the post-processing of
  // version `version` (null: the top) with profile `profileId` it runs.
  appProfileOf?: (entry: HistoryEntry) => AppProfileOffer | null;
  postProcessInAppProfile?: (
    id: number,
    version: VersionName | null,
    profileId: string,
  ) => Promise<void>;
  // DanyWhere: the providers of the settings, for where a version was sent.
  providers: { id: string; label: string }[];
  // DanyWhere (V2): the later entries loaded that took this one as context
  // (`contextUsersOf`).
  contextUsers?: readonly HistoryEntry[];
  // DanyWhere: some entry of the list has the sign of where it was computed
  // (`computePlace`); a row without one keeps the sign's place then.
  placeColumn?: boolean;
  cancelTranscription: (id: number) => Promise<void>;
  // DanyWhere: the entry's versions (`history_versions`).
  saveVersion: (
    id: number,
    base: VersionName,
    text: string,
    mode: SaveVersionMode,
  ) => Promise<Result<HistoryEntry, string>>;
  moveVersion: (
    id: number,
    from: VersionName,
    to: VersionName,
  ) => Promise<Result<HistoryEntry, string>>;
  deleteVersion: (
    id: number,
    version: VersionName,
  ) => Promise<Result<HistoryEntry, string>>;
}

const VERSIONS = "settings.history.versions";

const NO_CONTEXT_USERS: readonly HistoryEntry[] = [];

// DanyWhere: the actions of the entry beside the list, at the top of its
// half of the page, over its head.
const ACTIONS_BESIDE =
  "absolute end-2 top-px z-20 flex h-9 items-center bg-background ps-2";

// DanyWhere: the half of the page beside the list (`PLACE_BESIDE` in
// `HistorySettings.tsx` draws its frame).
const VIEW_BESIDE = "absolute inset-y-0 end-0 start-[27rem] flex flex-col";

const Entry: React.FC<HistoryEntryItemProps> = ({
  entry,
  newest,
  expanded,
  onOpenChange,
  beside = false,
  onWorkIn,
  works,
  dictation,
  onShowWindow,
  onShowApp,
  onShowProfile,
  highlight,
  appHighlight,
  titleHighlight,
  job,
  onToggleSaved,
  onCopyText,
  getAudioUrl,
  deleteAudio,
  onGone,
  postProcess,
  reprocess,
  promptItems,
  promptMenuUsable,
  appProfileOf,
  postProcessInAppProfile,
  providers,
  contextUsers = NO_CONTEXT_USERS,
  placeColumn = false,
  cancelTranscription,
  saveVersion,
  moveVersion,
  deleteVersion,
}) => {
  const { t, i18n } = useTranslation();
  const osType = useOsType();
  const models = useModelStore((s) => s.models);
  // DanyWhere: why an entry has no recording (review of 2026-12-05,
  // finding 24).
  const recordingGoneKey = entry.recording_not_saved
    ? "settings.history.recordingNotSaved"
    : "settings.history.recordingRemoved";
  const detailsId = useId();
  const headId = useId();
  // DanyWhere: open in its row's place; beside the list its row is a line.
  const openInPlace = expanded && !beside;
  const rowRef = useRef<HTMLButtonElement>(null);
  const toggle = () => {
    // WebKit gives a clicked button no focus; the arrow keys go on from it.
    rowRef.current?.focus({ preventScroll: true });
    // Beside the list a click chooses, and the chosen one stays.
    onOpenChange(entry.id, beside || !expanded);
  };
  const workIn = () => onWorkIn?.(entry.id);
  // Beside the list a button of the entry's works in it as well, but for
  // the bin, after which there is nothing to stay with.
  const binRef = useRef<HTMLSpanElement>(null);
  const workWithButton = (event: React.MouseEvent) => {
    if (!binRef.current?.contains(event.target as Node)) workIn();
  };
  const [showCopied, setShowCopied] = useState(false);
  // Pressed cancel: a running job stops after its current chunk.
  const [cancelling, setCancelling] = useState(false);
  // DanyWhere: the version chosen, a correction and an instruction being
  // typed, which wait in the page while the entry doesn't show.
  const { id } = entry;
  const work = useSyncExternalStore(
    useCallback((tell) => works.subscribe(id, tell), [works, id]),
    () => works.of(id),
  );
  const { chosen, switchedIn, editing, draft, instructing, instruction } = work;
  const setWork = (change: Partial<EntryWork>) => works.change(id, change);
  const [saving, setSaving] = useState(false);

  // Queued, or being transcribed or post-processed in the background.
  const retrying = job !== undefined;
  useEffect(() => {
    if (!retrying) setCancelling(false);
  }, [retrying]);
  // DanyWhere: the entry's result, the top version, whichever made it: the
  // transcription may be deleted (`history_versions`).
  const hasTranscription = hasText(entry);
  // DanyWhere: the version shown; during a search the one that matches.
  const shown = shownVersion(
    entry,
    highlight,
    chosen,
    highlight !== null && switchedIn === highlight,
  );
  const text = versionText(entry, shown);
  const matching = useMemo(
    () => matchingVersions(entry, highlight),
    [entry, highlight],
  );
  // DanyWhere: where the search matches the shown text, and the app or file
  // the row names.
  const highlights = useMemo(
    () => matchRanges(text, highlight),
    [text, highlight],
  );
  const snippet = useMemo(
    () => rowSnippet(text, highlights),
    [text, highlights],
  );
  const source = rowSource(entry);
  const sourceLabel = source?.label ?? null;
  // DanyWhere (V7): where the entry's content went outside this computer,
  // for the cloud in its closed row.
  const sent = useMemo(
    () => sentSummary(entry, contextUsers),
    [entry, contextUsers],
  );
  // DanyWhere (user, 2026-12-08): each DanyWhere server that got its
  // recording has a line of its own, before the one that names the
  // providers its requests went to; what may have gone, and an entry of
  // which nobody can tell, say so in words of their own (`cloudTooltip`,
  // by the same value as the line "Sent").
  const sentBadge = cloudTooltip(
    sent,
    t,
    (id) => providerLabel(providers, id, t),
    i18n.language,
  );
  const sourceHighlights = useMemo(
    () => (sourceLabel ? matchRanges(sourceLabel, titleHighlight) : []),
    [sourceLabel, titleHighlight],
  );

  /** Shows version `index` (null: the top) as the user's choice. */
  const show = (index: number | null) => {
    setWork({ chosen: index, switchedIn: highlight });
  };

  const handleLoadAudio = useCallback(
    () => getAudioUrl(entry.file_name),
    [getAudioUrl, entry.file_name],
  );

  const handleCopyText = async () => {
    if (!hasTranscription) {
      return;
    }

    const copied = await onCopyText(text);
    if (copied !== "copied") {
      if (copied === "failed") {
        notify({ cause: "person", title: t("settings.history.copyError") });
      }
      return;
    }

    setShowCopied(true);
    setTimeout(() => setShowCopied(false), 2000);
  };

  // DanyWhere: an edit of a version below the top is saved on top as a new
  // version; nothing goes, so nothing asks.
  const startEditing = (base: number) => {
    if (retrying || editing !== null || saving) return;
    const named = nameVersion(entry, base);
    if (!named) return;
    const { text: stored, steps } = named;
    setWork({ editing: base, draft: stored, stored, steps });
  };

  // The version being corrected as it was when that began, and where it is
  // now; one that is gone (-1) is saved as a new version.
  const edited: VersionName | null =
    editing === null
      ? null
      : { index: editing, text: work.stored, steps: [...work.steps] };
  const editedAt = edited && (placeOf(entry, edited) ?? -1);
  const saveModesOfEdit = editedAt === null ? [] : saveModes(entry, editedAt);
  const defaultMode =
    editedAt === null ? null : defaultSaveMode(entry, editedAt);

  const saveEdit = async (mode: SaveVersionMode) => {
    if (edited === null || saving || draft.trim().length === 0) return;
    // Unchanged: nothing to save, and nothing above it goes.
    if (draft.trim() === edited.text.trim()) {
      setWork({ editing: null });
      return;
    }
    setSaving(true);
    try {
      const result = await saveVersion(entry.id, edited, draft, mode);
      if (result.status !== "ok") throw new Error(String(result.error));
      setWork({ editing: null });
      // What was saved is the top now.
      show(null);
    } catch (error) {
      console.error("Failed to save the version:", error);
      notify({
        cause: { app: "HistoryNotChanged" },
        title: t(`${VERSIONS}.saveError`),
      });
    } finally {
      setSaving(false);
    }
  };

  const handleEditKeyDown = (
    event: React.KeyboardEvent<HTMLTextAreaElement>,
  ) => {
    if (event.key === "Escape") {
      event.preventDefault();
      setWork({ editing: null });
    } else if (isSaveShortcut(event) && defaultMode !== null) {
      event.preventDefault();
      void saveEdit(defaultMode);
    }
  };

  // DanyWhere: moving or deleting a version, without asking. The version
  // shown stays in view: it follows a move, and when it is the one deleted
  // the entry shows its top.
  const changeVersions = async (
    change: () => Promise<Result<HistoryEntry, string>>,
  ) => {
    const seen = nameVersion(entry, shown);
    setSaving(true);
    try {
      const result = await change();
      if (result.status !== "ok") {
        if (result.error === "no_such_version") {
          notify({
            cause: "person",
            title: t(`${VERSIONS}.gone`),
            level: "warning",
          });
          return;
        }
        throw new Error(String(result.error));
      }
      const follow = seen && placeOf(result.data, seen);
      show(follow === topIndex(result.data) ? null : follow);
    } catch (error) {
      console.error("Failed to move or delete a version:", error);
      notify({
        cause: { app: "HistoryNotChanged" },
        title: t(`${VERSIONS}.changeError`),
      });
    } finally {
      setSaving(false);
    }
  };

  const moveVersionTo = (from: number, to: number) => {
    const [moved, past] = [nameVersion(entry, from), nameVersion(entry, to)];
    if (moved && past) {
      void changeVersions(() => moveVersion(entry.id, moved, past));
    }
  };

  // The version's menu goes with the last but one: the keyboard then goes on
  // from the row, near "Undo", not from nowhere.
  const leadToRow = useRef(false);
  useLayoutEffect(() => {
    if (!leadToRow.current || saving) return;
    leadToRow.current = false;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) {
      rowRef.current?.focus({ preventScroll: true });
    }
  }, [saving]);

  const deleteVersionAt = (index: number) => {
    const named = nameVersion(entry, index);
    if (!named) return;
    leadToRow.current = true;
    void changeVersions(() => deleteVersion(entry.id, named));
  };

  // DanyWhere: ✨ post-processes the current version, the one shown; the
  // result goes on top, where the entry then shows it. Every version stays.
  // With the entry's spoken instruction, if it has one, as it was dictated.
  const shownName = () => nameVersion(entry, shown);
  const runPostProcess = () => {
    void reprocess(entry.id, "post_process", shownName(), null, true);
    show(null);
  };

  // DanyWhere (strand Z1): the same without the spoken instruction.
  const runWithoutInstruction = () => {
    void reprocess(entry.id, "post_process", shownName(), null, false);
    show(null);
  };

  // DanyWhere (user, 2026-11-29): the same with an instruction of one's
  // own, typed or dictated in its field, instead of the spoken one. The
  // field lives in the open entry, so a closed one opens for it.
  const instructionRef = useRef<HTMLTextAreaElement>(null);
  // Opened there, the field takes the focus as soon as it shows.
  const leadIntoField = useRef(false);
  useLayoutEffect(() => {
    if (!leadIntoField.current || !instructionRef.current) return;
    leadIntoField.current = false;
    instructionRef.current.focus({ preventScroll: true });
  });
  const closeInstruction = useCallback(() => {
    works.change(id, { instructing: false, instruction: "" });
    // A dictation still under way then goes its usual way.
    dictation.release(id);
  }, [works, dictation, id]);
  const openInstruction = () => {
    leadIntoField.current = true;
    setWork({ instructing: true });
    onOpenChange(entry.id, true);
  };
  const runWithInstruction = (own: string) => {
    closeInstruction();
    setWork({ sent: own });
    void reprocess(entry.id, "post_process", shownName(), null, true, own);
    show(null);
  };
  const hasSpokenInstruction =
    (entry.spoken_instruction ?? "").trim().length > 0;

  // DanyWhere (H6): one prompt of the library, chosen by name, on the
  // version shown; its result goes on top too.
  const runPrompt = (promptId: string) => {
    void reprocess(entry.id, "post_process", shownName(), [promptId], true);
    show(null);
  };

  // DanyWhere: the version shown with the profile the entry's application
  // has today, as a dictation into it would be post-processed; its result
  // goes on top too.
  const appProfile = appProfileOf?.(entry) ?? null;
  const runInAppProfile = (profileId: string) => {
    void postProcessInAppProfile?.(entry.id, shownName(), profileId);
    show(null);
  };

  // DanyWhere: the new transcription goes on top; every version stays.
  const runRetranscribe = (mode: ReprocessMode) => {
    void reprocess(entry.id, mode, null, null, true);
    show(null);
  };

  const handleDeleteEntry = async () => {
    try {
      await deleteAudio(entry.id);
    } catch (error) {
      console.error("Failed to delete entry:", error);
      notify({
        cause: { app: "HistoryNotChanged" },
        title: t("settings.history.deleteError"),
      });
    }
  };

  // DanyWhere (V5): the row shows the time, its tooltip the full date and
  // the speech model of its latest transcription, when known.
  const formattedDate = formatDateTime(String(entry.timestamp), i18n.language);
  const transcribedWith = entry.transcription_model?.trim()
    ? t("settings.history.versions.step.transcriptionModel", {
        model: modelName(entry.transcription_model, models, (m) =>
          getTranslatedModelName(m, t),
        ),
      })
    : undefined;
  // DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
  // könnte"): where that transcription was computed, for an entry made
  // while a DanyWhere server was set. A sign after the time says it, and
  // the time's tooltip says it in words; an entry made without a server
  // set shows neither.
  const computedWith = transcriptStep(entry)?.step.server ?? null;
  const place = computePlace(computedWith);
  const placeLabel =
    place === null
      ? null
      : placed(
          t,
          transcribedWith ?? t("settings.history.versions.step.transcription"),
          computedWith,
        );
  const madeLine = placeLabel ?? transcribedWith;
  const timeTitle = madeLine ? `${formattedDate}\n${madeLine}` : formattedDate;
  const saveKeys = osType === "macos" ? "⌘↩" : "Ctrl+Enter";

  let progressText = t("settings.history.transcribing");
  if (job?.state === "queued") {
    progressText = t("settings.history.waiting");
  } else if (job?.state === "post_processing") {
    progressText = t("settings.history.postProcessing");
  } else if (job?.state === "running" && job.percent > 0) {
    progressText = t("settings.history.transcribingPercent", {
      percent: job.percent,
    });
  }
  // Cancelled, interrupted by a quit, or failed. DanyWhere: a dictation
  // the server didn't take says why, as its notice did (`serverMissingOf`);
  // one never transcribed says that, by what its entry keeps
  // (`DictationRecord::not_transcribed`), and an entry from before that was
  // kept says failed, as it did; a file's entry keeps its words.
  const missingBecause = serverMissingOf(entry);
  const missingText = entry.source_name
    ? t("settings.history.notTranscribed")
    : missingBecause
      ? missingTextOf(t, missingBecause)
      : entry.dictation?.not_transcribed
        ? t("settings.history.notTranscribed")
        : t("settings.history.transcriptionFailed");

  // A click on the line, but on none of its controls, opens or closes it.
  const handleLineClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if ((event.target as Element).closest(INTERACTIVE)) return;
    toggle();
  };

  // The star, ✨, transcribing again and deleting: on hover, while the
  // keyboard is in the row, while ✨'s menu is open, and in the open entry.
  const actionsClass = expanded
    ? "flex items-center"
    : "hidden items-center group-hover/row:flex group-has-[:focus-visible]/row:flex has-[[aria-expanded=true]]:flex";

  return (
    <div
      id={`history-entry-${entry.id}`}
      className={`group/row ${openInPlace ? "pb-3" : ""}`}
    >
      <div
        onClick={handleLineClick}
        className={`flex items-center gap-1 px-2 cursor-pointer transition-colors ${
          beside && expanded
            ? "border-s-2 border-logo-primary bg-logo-primary/15"
            : `hover:bg-wash ${beside ? "border-s-2 border-transparent" : ""}`
        }`}
      >
        <button
          ref={rowRef}
          type="button"
          data-history-row={entry.id}
          aria-expanded={beside ? undefined : expanded}
          aria-current={beside && expanded ? "true" : undefined}
          aria-controls={expanded ? detailsId : undefined}
          onClick={toggle}
          className="flex flex-1 min-w-0 items-center gap-2 py-2.5 ps-1 rounded-md text-start text-sm cursor-pointer focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
        >
          {!beside && (
            <ChevronRight
              width={14}
              height={14}
              aria-hidden="true"
              className={`shrink-0 text-ink-3 transition-transform ${
                expanded ? "rotate-90" : "rtl:rotate-180"
              }`}
            />
          )}
          <time
            dateTime={new Date(entry.timestamp * 1000).toISOString()}
            title={timeTitle}
            className="shrink-0 tabular-nums text-ink-2"
          >
            {timeOfDay(entry.timestamp, i18n.language)}
          </time>
          {/* DanyWhere: where its text was computed (see `place`): a cloud
              for the server, a laptop for this computer, in the warning
              colour when the server didn't answer or failed. */}
          {place !== null && placeLabel !== null && (
            <span
              role="img"
              aria-label={placeLabel}
              title={placeLabel}
              data-compute-place={place}
              className={`flex shrink-0 items-center ${
                place === "server"
                  ? "text-moss"
                  : place === "here_instead"
                    ? "text-warning"
                    : "text-ink-3"
              }`}
            >
              {place === "server" ? (
                <Cloud width={BADGE_ICON} height={BADGE_ICON} />
              ) : (
                <Laptop width={BADGE_ICON} height={BADGE_ICON} />
              )}
            </span>
          )}
          {/* A row without the sign keeps its place beside rows that have
              one, so that the columns after it stay aligned. */}
          {place === null && placeColumn && (
            <span
              aria-hidden="true"
              data-compute-place-none
              className="shrink-0"
              style={{ width: BADGE_ICON }}
            />
          )}
          <span
            className={`flex shrink-0 items-center gap-1 min-w-0 text-ink-2 ${
              openInPlace ? "max-w-[60%]" : "w-20"
            }`}
            title={source?.label}
          >
            {source?.kind === "file" && (
              <FileAudio
                width={13}
                height={13}
                aria-hidden="true"
                className="shrink-0"
              />
            )}
            {source && (
              <span className="truncate font-medium">
                <Highlighted text={source.label} ranges={sourceHighlights} />
              </span>
            )}
          </span>
          <span className="min-w-0 flex-1 truncate">
            {!openInPlace &&
              (retrying ? (
                <span className="italic" style={TRANSCRIBE_PULSE}>
                  {progressText}
                </span>
              ) : hasTranscription ? (
                <Highlighted text={snippet.text} ranges={snippet.ranges} />
              ) : (
                <span className="italic text-ink-3">{missingText}</span>
              ))}
          </span>
          {!openInPlace && (
            <RowBadges
              entry={entry}
              shown={shown}
              sent={sentBadge}
              giveWay={beside && !expanded}
            />
          )}
        </button>
        <div
          onClickCapture={beside && expanded ? workWithButton : undefined}
          className={
            beside && expanded ? ACTIONS_BESIDE : "flex shrink-0 items-center"
          }
        >
          <div className={actionsClass}>
            <IconButton
              onClick={() => onToggleSaved(entry.id)}
              active={entry.saved}
              title={keepRecordingTooltip(entry.saved, (key) => t(key))}
              label={t("settings.history.keepRecording.label")}
              pressed={entry.saved}
            >
              <Star
                width={16}
                height={16}
                fill={entry.saved ? "currentColor" : "none"}
              />
            </IconButton>
            {!retrying && (
              <>
                {/* DanyWhere: ✨ on the version shown. */}
                {hasTranscription && (
                  <PostProcessButton
                    availability={postProcess}
                    onRun={runPostProcess}
                    prompts={promptItems}
                    onRunPrompt={runPrompt}
                    menuUsable={promptMenuUsable}
                    disabled={editing !== null || saving}
                    onRunWithoutInstruction={
                      hasSpokenInstruction ? runWithoutInstruction : undefined
                    }
                    onRunWithInstruction={openInstruction}
                    appProfile={
                      appProfile && postProcessInAppProfile
                        ? {
                            profile: profileDisplayName(
                              appProfile.profile,
                              t("tray.defaultSettings"),
                            ),
                            app: appProfile.app,
                            blocked: appProfile.blocked,
                            onRun: () => runInAppProfile(appProfile.profile.id),
                          }
                        : undefined
                    }
                  />
                )}
                {!entry.recording_removed && (
                  <IconButton
                    onClick={(event) =>
                      runRetranscribe(
                        retranscribeMode(event.shiftKey, postProcess),
                      )
                    }
                    disabled={editing !== null || saving}
                    title={t(
                      retranscribeTitleKey(
                        entry.post_process_requested,
                        postProcess,
                      ),
                    )}
                  >
                    <RotateCcw width={16} height={16} />
                  </IconButton>
                )}
              </>
            )}
            {/* DanyWhere (user, 2026-12-06, option a): an entry that went
                out as context stays in the later dictations' stored
                requests when it is deleted; the tooltip says so. */}
            <span ref={binRef} className="flex">
              <IconButton
                onClick={(event) => {
                  // The second click of a double click would delete the next
                  // entry, which has moved up under the mouse.
                  if (event.detail <= 1) void handleDeleteEntry();
                }}
                title={
                  wentOutAsContext(sent)
                    ? `${t("settings.history.delete")}\n${t(
                        "settings.history.sent.deleteKeepsText",
                      )}`
                    : t("settings.history.delete")
                }
                label={t("settings.history.delete")}
              >
                <Trash2 width={16} height={16} />
              </IconButton>
            </span>
          </div>
          {/* A running job can always be cancelled. */}
          {retrying && (
            <IconButton
              onClick={() => {
                setCancelling(true);
                void cancelTranscription(entry.id);
              }}
              disabled={cancelling}
              title={t("settings.history.cancelTranscription")}
            >
              <X width={16} height={16} />
            </IconButton>
          )}
          {entry.recording_removed ? (
            <span
              role="img"
              aria-label={t(recordingGoneKey)}
              title={t(recordingGoneKey)}
              className="p-1.5 text-text/20"
            >
              <Play width={14} height={14} />
            </span>
          ) : (
            <AudioPlayer
              onLoadRequest={handleLoadAudio}
              variant={expanded ? "inline" : "compact"}
            />
          )}
          <IconButton
            onClick={handleCopyText}
            disabled={!hasTranscription || retrying}
            title={t("settings.history.copyToClipboard")}
          >
            {showCopied ? (
              <Check width={16} height={16} />
            ) : (
              <Copy width={16} height={16} />
            )}
          </IconButton>
        </div>
      </div>

      {expanded && (
        <div
          id={detailsId}
          role={beside ? "region" : undefined}
          aria-labelledby={beside ? headId : undefined}
          onFocusCapture={workIn}
          onPointerDownCapture={workIn}
          className={beside ? VIEW_BESIDE : undefined}
        >
          {beside && (
            <h3
              id={headId}
              title={timeTitle}
              className="flex h-10 shrink-0 items-center border-b border-line ps-4 pe-56 text-sm font-medium text-ink-2"
            >
              <span className="truncate">{formattedDate}</span>
            </h3>
          )}
          <div
            className={`flex flex-col gap-2 pe-4 ${
              beside
                ? "min-h-0 flex-1 overflow-y-auto overscroll-contain ps-4 py-3"
                : "ps-9"
            }`}
          >
            {/* DanyWhere: the app and the window it was dictated in; each
              shows its dictations, and the button at it changes it. */}
            <EntryPlaceLine
              entry={entry}
              onShowWindow={onShowWindow}
              onShowApp={onShowApp}
              highlightApp={appHighlight}
              highlightTitle={titleHighlight}
              onGone={onGone}
            />

            <div className="flex flex-col items-start gap-1">
              {/* DanyWhere: the text in a box that scrolls and can be resized;
                a click into it, or its hidden edit button (Tab, then Enter
                or Space), edits the version shown (no pencil since the user
                found it superfluous, 2026-11-16). */}
              {hasTranscription && !retrying && (
                <HistoryTextBox
                  text={text}
                  highlights={highlights}
                  newest={newest}
                  beside={beside}
                  editing={editing !== null}
                  draft={draft}
                  onDraftChange={(next) => setWork({ draft: next })}
                  onKeyDown={handleEditKeyDown}
                  onActivate={
                    editing === null && !saving
                      ? () => startEditing(shown)
                      : undefined
                  }
                  editLabel={t("settings.history.edit")}
                  className="italic"
                />
              )}
              {(retrying || !hasTranscription) && (
                <p
                  className={`italic text-sm w-full ${retrying ? "" : "text-ink-3"}`}
                  style={retrying ? TRANSCRIBE_PULSE : undefined}
                >
                  {retrying ? progressText : missingText}
                </p>
              )}
              {/* DanyWhere: where what keeps the server from taking it is
                mended: the page Server, where one signs in. */}
              {!retrying && !hasTranscription && missingBecause && (
                <div>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => openLocation(SERVER_PAGE)}
                  >
                    {t(missingButton(missingBecause))}
                  </Button>
                </div>
              )}
              {/* DanyWhere: the saves the version allows; the default one is
                highlighted and on ⌘↩. */}
              {editing !== null && !retrying && (
                <div className="flex flex-wrap items-center gap-2 pt-1">
                  {saveModesOfEdit.map((mode) => {
                    const label =
                      mode === "replace"
                        ? t(`${VERSIONS}.save`)
                        : t(`${VERSIONS}.saveAsNew`);
                    const hint =
                      mode === "replace"
                        ? t(`${VERSIONS}.saveHint`)
                        : t(`${VERSIONS}.saveAsNewHint`);
                    return (
                      <Button
                        key={mode}
                        size="sm"
                        variant={mode === defaultMode ? "primary" : "secondary"}
                        onClick={() => void saveEdit(mode)}
                        disabled={saving || draft.trim().length === 0}
                        title={
                          mode === defaultMode
                            ? t(`${VERSIONS}.withShortcut`, {
                                hint,
                                keys: saveKeys,
                              })
                            : hint
                        }
                      >
                        {label}
                      </Button>
                    );
                  })}
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => setWork({ editing: null })}
                  >
                    {t(`${VERSIONS}.cancel`)}
                  </Button>
                </div>
              )}
              {/* DanyWhere: an instruction of one's own for ✨. */}
              {instructing && !retrying && editing === null && (
                <InstructionField
                  entryId={entry.id}
                  text={instruction}
                  onChange={(next) => setWork({ instruction: next })}
                  dictation={dictation}
                  boxRef={instructionRef}
                  onRun={runWithInstruction}
                  onCancel={closeInstruction}
                />
              )}
              {/* DanyWhere (V1): the same lines for every entry, in this
                order; while a version is edited they all stay (V5), and
                only the track can't be used: showing another version
                would drop the draft. First the versions: one named as one,
                more on the track. */}
              {hasTranscription && !retrying && (
                <VersionTrack
                  entry={entry}
                  shown={shown}
                  matching={matching}
                  onShow={show}
                  onMove={moveVersionTo}
                  onDelete={deleteVersionAt}
                  disabled={saving || editing !== null}
                />
              )}
              {/* DanyWhere: the post-processing of the version shown (user,
                2026-11-29), or that it had none. */}
              {hasTranscription && !retrying && (
                <MadeWithLine
                  entry={entry}
                  shown={shown}
                  onShowProfile={
                    onShowProfile
                      ? (profile) => onShowProfile(profile, entry.timestamp)
                      : undefined
                  }
                />
              )}
              {/* DanyWhere: the last post-processing that gave no text,
                marked as failed (`FailedStepLine`). */}
              {!retrying && entry.dictation?.failed_step && (
                <FailedStepLine step={entry.dictation.failed_step} />
              )}
              {/* DanyWhere: the parts its text was made of, each with where
                it came from, where its dictation had text pieces. */}
              {!retrying && <TextPartsLine parts={entry.text_parts} />}
              {/* DanyWhere: the instruction spoken for its post-processing,
                with its audio (F6). */}
              {!retrying && (
                <SpokenInstructionLine
                  instruction={entry.spoken_instruction}
                  audioFile={entry.spoken_instruction_file}
                  recordingRemoved={entry.recording_removed}
                  highlight={highlight}
                  getAudioUrl={getAudioUrl}
                />
              )}
              {/* DanyWhere: its context and the selected text; the line
                "Context" stands above the line "Sent" (user, 2026-12-08,
                "88"). */}
              {!retrying && (
                <EntryContextInfo entry={entry} onShowWindow={onShowWindow} />
              )}
              {/* DanyWhere (V2): what left this computer, and on request
                every request word for word. */}
              {!retrying && (
                <SentLine
                  entry={entry}
                  contextUsers={contextUsers}
                  providers={providers}
                />
              )}
            </div>

            {entry.recording_removed && (
              <p className="text-xs text-ink-3">{t(recordingGoneKey)}</p>
            )}
          </div>
        </div>
      )}
    </div>
  );
};

/** DanyWhere: drawn again only when its own values change: History keeps
 * every entry it loaded, thousands in a long one, and each step in it (an
 * entry chosen, a dictation added, a letter typed) concerns a few. */
export const HistoryEntryItem = memo(Entry);
