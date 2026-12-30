import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "./RecordingOverlay.css";
import { commands, events } from "@/bindings";
import type {
  CircleSign,
  CollectedNotice,
  KeyHint,
  DictationInstruction,
  KeyLockHint,
  PreviewHint,
  Notice,
  ServerSign,
  TextSign,
  StreamPhase,
  StreamPhaseEvent,
  StreamTextEvent,
  StreamWorkKind,
} from "@/bindings";
import { ContextGlyphIcon } from "@/components/icons/ContextGlyphIcon";
import { NoticeBadgeIcon } from "@/components/icons/NoticeBadgeIcon";
import { PaperclipGlyphIcon } from "@/components/icons/PaperclipGlyphIcon";
import { TextPiecesGlyphIcon } from "@/components/icons/TextPiecesGlyphIcon";
import { ProfileGlyphIcon } from "@/components/icons/ProfileGlyphIcon";
import i18n, { syncLanguageFromSettings } from "@/i18n";
import { noticeDisplay, noticeTitle as titleOfNotice } from "@/lib/notices";
import {
  contextGlyph,
  instructionPill,
  piecesCount,
  piecesGlyph,
  piecesLength,
  profileGlyph,
  profileNoticeLayout,
  recordingPill,
  waitingKeysCount,
  workingPill,
} from "@/lib/overlayProfile";
import type {
  DictationPieces,
  DictationSegment,
  GivenWay,
  OverlayProfile,
  PillLayout,
  ProfileGlyph,
} from "@/lib/overlayProfile";
import { getLanguageDirection } from "@/lib/utils/rtl";
import { LabelPill } from "./LabelPill";
import { CirclePill } from "./CirclePill";
import { KeyHintPill, keyHintText } from "./KeyHintPill";
import { collectedNoticeText } from "./collectedNotice";
import { InsertButton, KeyLockLines, NoEndLine } from "./KeyLockLines";
import { PreviewHintLines } from "./PreviewHintLines";
import { ReadyNotice } from "./ReadyNotice";
import { UndoPill } from "./UndoPill";
import { ServerSignGlyph } from "./ServerSign";
import {
  alongSentence,
  textNames,
  TextSignGlyph,
  withAudioSentence,
} from "./TextSign";
import { asSentence, inARow } from "@/lib/whereTextGoes";

/** No ➤: the text stays on this computer, until the overlay hears otherwise. */
const NO_TEXT_SIGN: TextSign = {
  sent: null,
  with_audio: null,
  along: null,
  others: [],
};

type OverlayState =
  | "recording"
  | "streaming"
  | "transcribing"
  | "processing"
  | "notice"
  | "live_notice"
  | "clipboard"
  | "ready"
  | "not_ready"
  | "one_profile"
  | "profile"
  | "collected"
  | "collected_undo"
  | "key_hint"
  | "circle";

const isNoticeState = (state: OverlayState) =>
  state === "notice" || state === "live_notice";

// Number of reactive bars in the waveform (the simple, smoothed style shared by
// every overlay form). Mic levels arrive as 16 FFT buckets; we take the first N.
const WAVE_BARS = 9;

// Only call out a model load in the Live preview once it has run this long.
// Warm loads finish in well under this (~0.2s on Apple Silicon, ~1.5s on a
// Windows CPU backend), so the common case never flashes a loading notice while
// the user is speaking; cold loads can take 40s+.
const SLOW_MODEL_LOAD_MS = 2000;

// Matches the delay in `hide_recording_overlay`, so a notice can fade out.
const OVERLAY_FADE_MS = 300;

// 13px padding on each side, the 16px badge and its 7px gap.
const NOTICE_PILL_CHROME = 49;

/** No live text yet, and none to mark: a recording starts with it. */
const NO_TEXT: StreamTextEvent = {
  committed: "",
  tentative: "",
  confirms_while_recording: false,
};

const RecordingOverlay: React.FC = () => {
  const { t } = useTranslation();
  const [isVisible, setIsVisible] = useState(false);
  const [state, setState] = useState<OverlayState>("recording");
  // `Stream::play()` returning does not mean hardware callbacks are flowing.
  // Stay visually in an arming state until the backend processes the first
  // actual microphone sample chunk.
  const [captureReady, setCaptureReady] = useState(false);
  // Recording starts while the model loads in the background. Say so, otherwise
  // a cold start looks like an empty Live preview that ignores speech, then a
  // hung "Transcribing..." spinner. Once recording stops, any in-flight load is
  // the wait, so the working label reflects it immediately; the Live notice
  // waits for the load to be slow so fast loads don't flash it mid-speech.
  const [modelLoading, setModelLoading] = useState(false);
  const [modelLoadSlow, setModelLoadSlow] = useState(false);
  const modelLoadTimerRef = useRef<ReturnType<typeof setTimeout>>();
  // DanyWhere: a post-processing request waits for the local model to load
  // or to be prepared (`local_llm::activity`), so the working label says
  // that instead of "Processing..."; the warm-up at a recording's start
  // alone never sets it.
  const [localModelWaits, setLocalModelWaits] = useState(false);
  // Latched per Live session: once the loading notice has opened the panel, keep
  // it open after the load so it doesn't collapse and reopen when text arrives.
  const [loadNoticeShown, setLoadNoticeShown] = useState(false);
  const [levels, setLevels] = useState<number[]>(Array(WAVE_BARS).fill(0));
  const [streamText, setStreamText] = useState<StreamTextEvent>(NO_TEXT);
  const [phase, setPhase] = useState<StreamPhase>("listening");
  const [workKind, setWorkKind] = useState<StreamWorkKind>("transcribing");
  const [elapsed, setElapsed] = useState(0);
  // DanyWhere: when the recording's first samples came, so its time is the
  // recording's also after a notice covered the panel and gave it back.
  const readyAtRef = useRef<number | null>(null);
  // Bumped on each new streaming session so the Live card remounts fresh (replays
  // the pop-in, and never animates in from the previous panel's open size).
  const [session, setSession] = useState(0);
  // Overlay placement (top vs bottom of the screen). The Live panel grows downward
  // from a top overlay (oldest line under the pill) and upward from a bottom one.
  const [position, setPosition] = useState<"top" | "bottom">("bottom");
  // True once live text overflows the cap. A top overlay fades its top edge only
  // while overflowing, so the resting first line stays crisp flush under the pill.
  const [overflowing, setOverflowing] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  // DanyWhere: what a shortcut of the collected context did.
  const [collected, setCollected] = useState<CollectedNotice | null>(null);
  // The removal its "Undo" brings back; null: it has none.
  const [removal, setRemoval] = useState<number | null>(null);
  // DanyWhere: why a press of a shortcut came to nothing (`key_hints`).
  const [keyHint, setKeyHint] = useState<KeyHint | null>(null);
  // DanyWhere: the state the workflow is in now (`circle_sign`).
  const [circle, setCircle] = useState<CircleSign | null>(null);
  // DanyWhere: the profile a switch (sidebar, tray, or the shortcut of
  // choosing the profile by application) names, with that switch's state.
  const [noticeProfile, setNoticeProfile] = useState<OverlayProfile | null>(
    null,
  );
  // DanyWhere: the profile this dictation runs with, shown next to its
  // waveform and working label; null: only one profile, nothing to show.
  const [dictationProfile, setDictationProfile] =
    useState<OverlayProfile | null>(null);
  // DanyWhere: whether this dictation sends context, shown as a speech
  // bubble after its profile.
  const [dictationContext, setDictationContext] = useState(false);
  // DanyWhere: the dictation records a spoken instruction now; null: its
  // text, as before (`dictation_flow/instruction.rs`).
  const [instruction, setInstruction] = useState<DictationInstruction | null>(
    null,
  );
  // DanyWhere: "Forward Typed Keys": how many keys typed meanwhile wait for
  // this dictation's text (`typed_keys::Forwarding`); 0: none, no sign.
  const [waitingKeys, setWaitingKeys] = useState(0);
  const [waitingCountWidth, setWaitingCountWidth] = useState(0);
  const waitingProbeRef = useRef<HTMLSpanElement>(null);
  // DanyWhere: the collected context (`collected_pill.rs`): how many pieces
  // and their length, live while the recording runs and what the dictation
  // took after it, as the backend says; null: none, nothing to show. The
  // text pieces have a sign of their own (`textPieces`).
  const [dictationPieces, setDictationPieces] =
    useState<DictationPieces | null>(null);
  const [textPieces, setTextPieces] = useState<DictationPieces | null>(null);
  const [textCountWidth, setTextCountWidth] = useState(0);
  const [textLengthWidth, setTextLengthWidth] = useState(0);
  const textCountProbeRef = useRef<HTMLSpanElement>(null);
  const textLengthProbeRef = useRef<HTMLSpanElement>(null);
  const [piecesCountWidth, setPiecesCountWidth] = useState(0);
  const [piecesLengthWidth, setPiecesLengthWidth] = useState(0);
  const piecesCountProbeRef = useRef<HTMLSpanElement>(null);
  const piecesLengthProbeRef = useRef<HTMLSpanElement>(null);
  // DanyWhere: what the recording says under its row while another app holds
  // the keys (`danywhere_core::key_lock`). The backend sends only changes and
  // takes it away when the recording ends, so a new one doesn't reset it.
  const [keyLock, setKeyLock] = useState<KeyLockHint | null>(null);
  // DanyWhere: why this recording shows no words
  // (`danywhere_core::preview_hint`).
  const [previewHint, setPreviewHint] = useState<PreviewHint | null>(null);
  // DanyWhere: no key ends the recording with its text where it is
  // (`danywhere_core::offered_recording`): the number of the offer of "Insert".
  // The backend takes it back as soon as a key does, or the recording ends.
  const [recordingOffer, setRecordingOffer] = useState<number | null>(null);
  // DanyWhere: the dictation waits for a language model's answer so long
  // that its text is offered without it (`danywhere_core::insert_now`). The
  // backend takes the offer back when the wait ends, however it does.
  const [insertOffer, setInsertOffer] = useState({ offered: false, turn: 0 });
  const [insertWordWidth, setInsertWordWidth] = useState(0);
  const insertProbeRef = useRef<HTMLSpanElement>(null);
  // DanyWhere: the dictation's audio goes to a server
  // (`danywhere_core::server_sign`), from its start on and on every change;
  // null: this computer transcribes, no sign.
  const [serverSign, setServerSign] = useState<ServerSign | null>(null);
  // DanyWhere: where the dictation's text goes (`danywhere_core::words_go::sign`):
  // ➤ with the receiver's name, what the cloud and the signs of what goes
  // along say of it; told with the cloud.
  const [textSign, setTextSign] = useState<TextSign>(NO_TEXT_SIGN);
  const [textNameWidth, setTextNameWidth] = useState(0);
  const textNameProbeRef = useRef<HTMLSpanElement>(null);
  const [textMoreWidth, setTextMoreWidth] = useState(0);
  const textMoreProbeRef = useRef<HTMLSpanElement>(null);
  const [instructionLabelWidth, setInstructionLabelWidth] = useState(0);
  const instructionProbeRef = useRef<HTMLSpanElement>(null);
  // DanyWhere: measured widths of the profile's name and the working label,
  // since a pill that shows a profile is as wide as its content.
  const [profileNameWidth, setProfileNameWidth] = useState(0);
  const [workLabelWidth, setWorkLabelWidth] = useState(0);
  const profileProbeRef = useRef<HTMLSpanElement>(null);
  const labelProbeRef = useRef<HTMLSpanElement>(null);
  // The "Insert Last Dictation" service's shortcut, e.g. ⌃⇧V; null: none.
  const [insertKeys, setInsertKeys] = useState<string | null>(null);
  const [noticeWidth, setNoticeWidth] = useState<number>();
  const noticeProbeRef = useRef<HTMLSpanElement>(null);
  const fadeTimerRef = useRef<ReturnType<typeof setTimeout>>();

  const smoothedLevelsRef = useRef<number[]>(Array(16).fill(0));
  // Live-text scroll-back: the text region "sticks" to the newest line while the
  // user is at the bottom; if they scroll up to read history, auto-follow pauses
  // until they scroll back down.
  const capRef = useRef<HTMLDivElement>(null);
  const pinnedRef = useRef(true);
  const direction = getLanguageDirection(i18n.language);

  useEffect(() => {
    const setupEventListeners = async () => {
      const unlistenNotice = await events.overlayNotice.listen((event) => {
        clearTimeout(fadeTimerRef.current);
        setNotice(event.payload);
      });

      const unlistenCollected = await events.collectedContextNotice.listen(
        (event) => {
          setCollected(event.payload.notice);
          setRemoval(event.payload.removal);
        },
      );

      const unlistenKeyHint = await events.keyHintShown.listen((event) =>
        setKeyHint(event.payload.hint),
      );

      const unlistenCircle = await events.circleShown.listen((event) =>
        setCircle(event.payload.sign),
      );

      const unlistenProfile = await events.overlayProfile.listen((event) =>
        setNoticeProfile(event.payload),
      );

      const unlistenDictationProfile =
        await events.overlayDictationProfile.listen((event) =>
          setDictationProfile(event.payload),
        );

      const unlistenDictationContext =
        await events.overlayDictationContext.listen((event) =>
          setDictationContext(event.payload),
        );

      const unlistenInstruction =
        await events.overlayDictationInstruction.listen((event) =>
          setInstruction(event.payload),
        );

      const unlistenWaitingKeys = await events.waitingKeysChanged.listen(
        (event) => setWaitingKeys(event.payload.keys),
      );

      const unlistenPieces = await events.dictationPiecesChanged.listen(
        (event) => {
          setDictationPieces(event.payload.shown?.context ?? null);
          setTextPieces(event.payload.shown?.text ?? null);
        },
      );

      const unlistenKeyLock = await events.keyLockHintChanged.listen((event) =>
        setKeyLock(event.payload.hint),
      );

      const unlistenPreviewHint = await events.previewHintChanged.listen(
        (event) => setPreviewHint(event.payload.hint),
      );
      const unlistenRecordingOffer = await events.recordingInsertOffered.listen(
        (event) => setRecordingOffer(event.payload.turn),
      );

      const unlistenInsertNow = await events.insertNowOffered.listen((event) =>
        // Two may arrive in the wrong order: the later one holds.
        setInsertOffer((now) =>
          event.payload.turn < now.turn ? now : event.payload,
        ),
      );

      const unlistenServerSign = await events.serverSignChanged.listen(
        (event) => {
          setServerSign(event.payload.sign);
          setTextSign(event.payload.text);
        },
      );

      const unlistenInsertKeys = await events.overlayReady.listen((event) =>
        setInsertKeys(event.payload.keys),
      );

      const unlistenShow = await events.showOverlay.listen(async (event) => {
        const overlayState = event.payload as OverlayState;
        clearTimeout(fadeTimerRef.current);
        if (!isNoticeState(overlayState)) setNotice(null);
        // Reset synchronously before settings I/O. A fast microphone can emit
        // recording-ready while the awaits below are in flight; resetting after
        // them would overwrite that event and leave the overlay stuck arming.
        if (overlayState === "recording" || overlayState === "streaming") {
          setCaptureReady(false);
          // A new recording starts with its text, and no keys wait yet.
          setInstruction(null);
          setWaitingKeys(0);
          smoothedLevelsRef.current = Array(16).fill(0);
          setLevels(Array(WAVE_BARS).fill(0));
          setStreamText(NO_TEXT);
        }

        await syncLanguageFromSettings();
        // The Live panel flows downward from a top overlay and upward from a
        // bottom one; read the placement so the layout can flip to match.
        try {
          const settings = await commands.getAppSettings();
          if (settings.status === "ok") {
            setPosition(
              settings.data.overlay_position === "top" ? "top" : "bottom",
            );
          }
        } catch {
          // Keep the previous/default placement if settings can't be read.
        }
        setState(overlayState);
        if (overlayState === "streaming") {
          setPhase("listening");
          setWorkKind("transcribing");
          setElapsed(0);
          setLoadNoticeShown(false);
          setSession((s) => s + 1); // remount the card fresh for this session
        }
        setIsVisible(true);
      });

      // DanyWhere: a notice that covered the running recording is over
      // (`danywhere_core::dictation_state::notice_return`): its pill or Live
      // panel comes back as the recording left it, with its time, words and
      // signs; nothing is reset as for a new recording.
      const unlistenReturn = await events.overlayGivenBack.listen((event) => {
        clearTimeout(fadeTimerRef.current);
        setNotice(null);
        setState(event.payload.live ? "streaming" : "recording");
        setIsVisible(true);
      });

      const unlistenHide = await events.hideOverlay.listen(() => {
        setIsVisible(false);
        setCaptureReady(false);
        // A notice keeps rendering while it fades. Dropping the transcript here
        // stops a later notice from showing an old session's text.
        clearTimeout(fadeTimerRef.current);
        fadeTimerRef.current = setTimeout(() => {
          setNotice(null);
          setStreamText(NO_TEXT);
          setInstruction(null);
        }, OVERLAY_FADE_MS);
      });

      const unlistenReady = await events.recordingReady.listen(() => {
        readyAtRef.current = Date.now();
        setElapsed(0);
        setCaptureReady(true);
      });

      const unlistenLevel = await events.micLevel.listen((event) => {
        const newLevels = event.payload as number[];
        // Exponential smoothing across the 16 buckets, then take the first N
        // bars for the shared waveform.
        const smoothed = smoothedLevelsRef.current.map((prev, i) => {
          const target = newLevels[i] || 0;
          return prev * 0.7 + target * 0.3;
        });
        smoothedLevelsRef.current = smoothed;
        setLevels(smoothed.slice(0, WAVE_BARS));
      });

      const unlistenStream = await events.streamTextEvent.listen((event) => {
        setStreamText(event.payload);
      });

      const unlistenPhase = await events.streamPhaseEvent.listen((event) => {
        const payload: StreamPhaseEvent = event.payload;
        setPhase(payload.phase);
        if (payload.kind) setWorkKind(payload.kind);
      });

      // The backend ends every `loading_started` with exactly one of completed
      // or failed, so only those end a load. Other events (e.g. `unloaded` from
      // the idle watcher) aren't ordered against an in-flight load and must not
      // clear it.
      const unlistenModel = await events.modelStateChanged.listen((event) => {
        const type = event.payload.event_type;
        if (type === "loading_started") {
          clearTimeout(modelLoadTimerRef.current);
          setModelLoading(true);
          setModelLoadSlow(false);
          modelLoadTimerRef.current = setTimeout(
            () => setModelLoadSlow(true),
            SLOW_MODEL_LOAD_MS,
          );
        } else if (type === "loading_completed" || type === "loading_failed") {
          clearTimeout(modelLoadTimerRef.current);
          setModelLoading(false);
          setModelLoadSlow(false);
        }
      });

      // Every change of the local model's activity or of `request_waits`
      // comes as one event, so the last one says whether a request waits.
      const unlistenLocalModel = await events.localModelActivityChanged.listen(
        (event) => {
          const { activity, request_waits } = event.payload;
          setLocalModelWaits(
            request_waits &&
              (activity.state === "loading" ||
                activity.state === "preparing" ||
                // The idle helper ends; the model loads right after.
                activity.state === "unloading"),
          );
        },
      );

      return () => {
        unlistenNotice();
        unlistenCollected();
        unlistenKeyHint();
        unlistenCircle();
        unlistenProfile();
        unlistenDictationProfile();
        unlistenDictationContext();
        unlistenInstruction();
        unlistenWaitingKeys();
        unlistenPieces();
        unlistenKeyLock();
        unlistenPreviewHint();
        unlistenRecordingOffer();
        unlistenInsertNow();
        unlistenServerSign();
        unlistenInsertKeys();
        unlistenShow();
        unlistenReturn();
        unlistenHide();
        unlistenReady();
        unlistenLevel();
        unlistenStream();
        unlistenPhase();
        unlistenModel();
        unlistenLocalModel();
        clearTimeout(modelLoadTimerRef.current);
        clearTimeout(fadeTimerRef.current);
      };
    };

    setupEventListeners();
  }, []);

  // Elapsed capture timer starts only once microphone samples are flowing.
  useEffect(() => {
    // DanyWhere: measured from the first samples, not counted while it
    // shows, so a notice in between doesn't hold the time up.
    if (state !== "streaming" || !isVisible || !captureReady) return;
    const tick = () => {
      const readyAt = readyAtRef.current;
      if (readyAt !== null) {
        setElapsed(Math.max(0, Math.floor((Date.now() - readyAt) / 1000)));
      }
    };
    tick();
    const id = setInterval(tick, 250);
    return () => clearInterval(id);
  }, [state, isVisible, captureReady]);

  // Stick to the bottom as text streams in — but only while pinned, so a user who
  // has scrolled up to read history isn't yanked back down by the next chunk.
  useLayoutEffect(() => {
    const el = capRef.current;
    if (!el) return;
    // Fade the top edge only once text actually overflows the cap.
    setOverflowing(el.scrollHeight > el.clientHeight + 1);
    if (pinnedRef.current) el.scrollTop = el.scrollHeight;
  }, [streamText]);

  // `session` re-runs this when a new Live session starts mid-load (e.g. a
  // retry during a cold load), since the reset doesn't change the other deps.
  useEffect(() => {
    if (modelLoadSlow && state === "streaming") setLoadNoticeShown(true);
  }, [modelLoadSlow, state, session]);

  // Each fresh streaming session starts pinned to the bottom, fade cleared.
  useEffect(() => {
    pinnedRef.current = true;
    setOverflowing(false);
  }, [session]);

  const shownNotice = notice && isNoticeState(state) ? notice : null;
  const noticeTitle = shownNotice
    ? t(titleOfNotice(shownNotice.code, shownNotice.detail))
    : "";

  // CSS can't animate to an intrinsic width, so a notice pill gets a measured one.
  useLayoutEffect(() => {
    const probe = noticeProbeRef.current;
    if (!probe) return;
    setNoticeWidth(
      Math.ceil(probe.getBoundingClientRect().width) + NOTICE_PILL_CHROME,
    );
  }, [noticeTitle, isVisible]);

  const transcribingLabel = modelLoading
    ? t("overlay.loadingModel")
    : t("overlay.transcribing");
  // DanyWhere: only post-processing waits for the local model, so its label
  // replaces "Processing..." alone; the speech model's loading label stays
  // with transcribing.
  const processingLabel = localModelWaits
    ? t("overlay.loadingLocalModel")
    : t("overlay.processing");
  const workLabel = (
    state === "streaming" ? workKind === "polishing" : state === "processing"
  )
    ? processingLabel
    : transcribingLabel;
  // DanyWhere: the profile name a pill shows: the switch's in its notice
  // (choosing by application), the dictation's in a session.
  const probedName =
    state === "profile" ? noticeProfile?.name : dictationProfile?.name;
  // A dictation's pill shows a segment after its waveform or label for its
  // profile (from two profiles on) or the bubble of Send Context. What is
  // selected shows nowhere: a dictation no longer looks at it (user,
  // 2026-12-16).
  const dictationContextGlyph = contextGlyph(dictationContext);
  const waitingText = waitingKeysCount(waitingKeys, i18n.language);
  // The collected context's paperclip, its number and its length.
  const dictationPiecesGlyph = piecesGlyph(dictationPieces);
  const piecesCountText = dictationPieces
    ? piecesCount(dictationPieces.pieces, i18n.language)
    : "";
  const piecesLengthText = dictationPieces
    ? piecesLength(dictationPieces.chars, i18n.language)
    : "";
  // The text pieces' sign, its number and its length.
  const textPiecesShown = textPieces !== null && textPieces.pieces > 0;
  const textCountText = textPieces
    ? piecesCount(textPieces.pieces, i18n.language)
    : "";
  const textLengthText = textPieces
    ? piecesLength(textPieces.chars, i18n.language)
    : "";
  const segmentShown =
    dictationProfile !== null ||
    dictationContextGlyph !== null ||
    dictationPiecesGlyph !== null ||
    textPiecesShown ||
    waitingText !== "" ||
    serverSign !== null ||
    textSign.sent !== null;
  // "Insert" beside the ✕, while post-processing is waited for.
  const insertsNow =
    insertOffer.offered &&
    (state === "processing" ||
      (state === "streaming" &&
        phase === "working" &&
        workKind === "polishing"));
  const insertWord = t("overlay.keyLock.insert");
  // The first receiver's name ➤ shows behind it and the other receivers'
  // count, measured for the pill's width.
  const { first: textName, more: textMore } = textNames(
    textSign,
    t,
    i18n.language,
  );
  // What the signs of what goes along add: whom it goes to, or that it
  // stays here.
  const along = alongSentence(textSign.along, t, i18n.language);

  // Like the notice: a pill that shows a profile gets a measured width.
  useLayoutEffect(() => {
    const name = profileProbeRef.current;
    if (name)
      setProfileNameWidth(Math.ceil(name.getBoundingClientRect().width));
    const label = labelProbeRef.current;
    if (label)
      setWorkLabelWidth(Math.ceil(label.getBoundingClientRect().width));
    const insertProbe = insertProbeRef.current;
    if (insertProbe)
      setInsertWordWidth(Math.ceil(insertProbe.getBoundingClientRect().width));
    const waiting = waitingProbeRef.current;
    if (waiting)
      setWaitingCountWidth(Math.ceil(waiting.getBoundingClientRect().width));
    const piecesNumber = piecesCountProbeRef.current;
    if (piecesNumber)
      setPiecesCountWidth(
        Math.ceil(piecesNumber.getBoundingClientRect().width),
      );
    const receiver = textNameProbeRef.current;
    if (receiver)
      setTextNameWidth(Math.ceil(receiver.getBoundingClientRect().width));
    const receivers = textMoreProbeRef.current;
    if (receivers)
      setTextMoreWidth(Math.ceil(receivers.getBoundingClientRect().width));
    const piecesChars = piecesLengthProbeRef.current;
    if (piecesChars)
      setPiecesLengthWidth(
        Math.ceil(piecesChars.getBoundingClientRect().width),
      );
    const textNumber = textCountProbeRef.current;
    if (textNumber)
      setTextCountWidth(Math.ceil(textNumber.getBoundingClientRect().width));
    const textChars = textLengthProbeRef.current;
    if (textChars)
      setTextLengthWidth(Math.ceil(textChars.getBoundingClientRect().width));
  }, [
    probedName,
    segmentShown,
    workLabel,
    waitingText,
    piecesCountText,
    piecesLengthText,
    textCountText,
    textLengthText,
    textName,
    textMore,
    insertsNow,
    insertWord,
    isVisible,
    state,
  ]);

  // DanyWhere: the instruction's label, measured for the pill's width.
  const instructionLabel = t("overlay.instruction");
  const recordsInstruction = instruction !== null;
  useLayoutEffect(() => {
    const label = instructionProbeRef.current;
    if (label)
      setInstructionLabelWidth(Math.ceil(label.getBoundingClientRect().width));
  }, [instructionLabel, recordsInstruction, isVisible]);

  if (!isVisible && !shownNotice) return null;

  // Re-pin when the user is within ~a line of the bottom; unpin otherwise.
  const handleStreamScroll = () => {
    const el = capRef.current;
    if (!el) return;
    pinnedRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 16;
  };

  const fmtTime = (s: number) =>
    `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

  // ---- Shared building blocks (one visual language for every overlay form) ----
  const waveform = (
    <div className={`swave ${captureReady ? "ready" : "arming"}`}>
      {levels.map((v, i) => (
        <i
          key={i}
          style={{
            height: `${Math.max(3, Math.min(18, 3 + Math.pow(v, 0.7) * 15))}px`,
          }}
        />
      ))}
    </div>
  );

  const cancelBtn = (
    <button
      className="sx"
      aria-label={t("overlay.cancel")}
      onClick={() => commands.cancelOperation()}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path
          d="M4 4 L12 12 M12 4 L4 12"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
      </svg>
    </button>
  );

  // DanyWhere: only a recording has keys to miss; what follows needs none.
  const records =
    state === "recording" || (state === "streaming" && phase !== "working");
  // Where only hold or instruction shortcuts don't work, the ends still do;
  // and where there is no end, that is what to say.
  const noEnd =
    records && (keyLock === null || keyLock.kind === "for_a_moment")
      ? recordingOffer
      : null;
  const keyLockHint = records && noEnd === null ? keyLock : null;
  const insertBtn =
    noEnd !== null ? (
      <InsertButton onInsert={() => commands.insertRecording(noEnd)} />
    ) : (
      keyLockHint &&
      keyLockHint.kind !== "for_a_moment" && (
        <InsertButton onInsert={() => commands.endRecordingInsertingOnly()} />
      )
    );
  // DanyWhere: the text as it was recognized, without the answer.
  const insertNowBtn = insertsNow && (
    <InsertButton
      onInsert={() => commands.insertWithoutWaiting(insertOffer.turn)}
    />
  );
  // Words that show after all need no reason for their absence; how the
  // recording ends without its keys matters more.
  const previewLines =
    noEnd === null &&
    keyLockHint === null &&
    (state === "recording" || (state === "streaming" && phase !== "working")) &&
    !streamText.committed &&
    !streamText.tentative
      ? previewHint
      : null;
  const hintLines =
    noEnd !== null ? (
      <NoEndLine />
    ) : keyLockHint ? (
      <KeyLockLines hint={keyLockHint} />
    ) : (
      previewLines && <PreviewHintLines hint={previewLines} />
    );
  const lockedClass = hintLines ? "locked" : "";

  // DanyWhere: the glyph of choosing the profile by application.
  const glyphElement = (glyph: ProfileGlyph | null) =>
    glyph === "dot" ? (
      <span className="sglyph dot">
        <span className="sdot ready" />
      </span>
    ) : glyph ? (
      <ProfileGlyphIcon glyph={glyph} className={`sglyph ${glyph}`} />
    ) : null;
  const dictationGlyph = dictationProfile
    ? profileGlyph(dictationProfile.mode, "dictation")
    : null;
  // What the pill's segment holds, for its width (`overlayProfile.ts`).
  const segmentParts: DictationSegment = {
    named: dictationProfile !== null,
    glyph: dictationGlyph !== null,
    context: dictationContextGlyph !== null,
    waiting: waitingText !== "" ? waitingCountWidth : null,
    pieces:
      dictationPiecesGlyph !== null
        ? { count: piecesCountWidth, length: piecesLengthWidth }
        : null,
    textPieces: textPiecesShown
      ? { count: textCountWidth, length: textLengthWidth }
      : null,
    server: serverSign !== null,
    text: textSign.sent !== null ? textNameWidth : null,
    textMore: textSign.sent !== null && textMore ? textMoreWidth : null,
    insert: insertsNow ? insertWordWidth : null,
  };
  // DanyWhere: separator, glyph and name of the dictation's profile, then
  // the bubble while it sends context, then the collected text pieces' page
  // with their number and length, then the collected context's paperclip
  // with the number of pieces and their length, then the keys
  // that wait, then the cloud while its audio goes to a server, after the
  // waveform or the working label; the layout's `nameMax` cuts a long name,
  // its `length` says whether the pieces' length fits, its `server` whether
  // the cloud does and its `gaveWay` which signs gave way to the cloud.
  const profileSegment = ({
    nameMax,
    length,
    textLength,
    piecesCount: contextCountShown,
    server,
    gaveWay,
    text,
    textName: textNamed,
    textNameMax,
  }: PillLayout) => {
    const kept = (sign: GivenWay) => !gaveWay?.includes(sign);
    const profileKept = dictationProfile !== null && kept("profile");
    return (
      segmentShown && (
        <span className="sprofile">
          <span className="ssep" />
          {profileKept && glyphElement(dictationGlyph)}
          {profileKept && (
            <span className="sprofile-name" style={{ maxWidth: nameMax }}>
              {dictationProfile.name}
            </span>
          )}
          {dictationContextGlyph && kept("context") && (
            <ContextGlyphIcon
              glyph={dictationContextGlyph}
              className="sctx"
              label={inARow([asSentence(t("overlay.contextGoesAlong")), along])}
            />
          )}
          {textPiecesShown && textPieces && (
            <span
              className="stxt"
              role="img"
              aria-label={t("overlay.textPiecesSign", {
                pieces: t("settings.collectedContext.pieces", {
                  count: textPieces.pieces,
                  n: textCountText,
                }),
                chars: t("settings.collectedContext.characters", {
                  count: textPieces.chars,
                  n: textLengthText,
                }),
              })}
            >
              <TextPiecesGlyphIcon className="stxt-glyph" />
              <span className="stxt-count" aria-hidden="true">
                {textCountText}
              </span>
              {textLength && (
                <span className="stxt-length" aria-hidden="true">
                  {`· ${textLengthText}`}
                </span>
              )}
            </span>
          )}
          {dictationPiecesGlyph && dictationPieces && kept("pieces") && (
            <span
              className={`sclip ${dictationPiecesGlyph === "pieces-off" ? "off" : ""}`}
              role="img"
              aria-label={(() => {
                const said = t(
                  dictationPiecesGlyph === "pieces"
                    ? "overlay.piecesGoAlong"
                    : "overlay.piecesStay",
                  {
                    count: dictationPieces.pieces,
                    // The length with its unit, in the plural its number
                    // takes.
                    size: t("settings.collectedContext.characters", {
                      count: dictationPieces.chars,
                      n: piecesLengthText,
                    }),
                  },
                );
                const named = t("overlay.contextPiecesSign", { what: said });
                return dictationPiecesGlyph === "pieces"
                  ? inARow([asSentence(named), along])
                  : named;
              })()}
            >
              <PaperclipGlyphIcon
                glyph={dictationPiecesGlyph}
                className="sclip-glyph"
              />
              {contextCountShown !== false && (
                <span className="sclip-count" aria-hidden="true">
                  {piecesCountText}
                </span>
              )}
              {length && (
                <span className="sclip-length" aria-hidden="true">
                  {`· ${piecesLengthText}`}
                </span>
              )}
            </span>
          )}
          {waitingText && kept("waiting") && (
            <span className="skeys">
              <svg
                className="skeys-glyph"
                viewBox="0 0 16 16"
                aria-hidden="true"
              >
                <rect
                  x="1.5"
                  y="4"
                  width="13"
                  height="8.5"
                  rx="1.5"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.3"
                />
                <path
                  d="M4 6.6h1M7.5 6.6h1M11 6.6h1M4 8.4h1M7.5 8.4h1M11 8.4h1M5.5 10.3h5"
                  stroke="currentColor"
                  strokeWidth="1.1"
                  strokeLinecap="round"
                />
              </svg>
              <span className="skeys-count">{waitingText}</span>
            </span>
          )}
          {serverSign && server && (
            <ServerSignGlyph
              sign={serverSign}
              textToo={withAudioSentence(textSign, t)}
              t={t}
            />
          )}
          {textSign.sent && text && kept("text") && (
            <TextSignGlyph
              sign={textSign}
              named={textNamed === true}
              nameMax={textNameMax}
              t={t}
              language={i18n.language}
            />
          )}
        </span>
      )
    );
  };
  // DanyWhere: a pill's label is cut only where the pill wouldn't fit its
  // window otherwise, since the paperclip and its number give way to
  // nothing but the cloud
  // (`overlayProfile.ts`, `labelMax`); else it keeps its own width.
  const labelCut = (
    { labelMax }: PillLayout,
    labelWidth: number,
  ): React.CSSProperties | undefined =>
    labelMax !== undefined && labelMax < labelWidth
      ? { maxWidth: labelMax }
      : undefined;
  // DanyWhere: the instruction's label, measured for the pill's width in
  // the label's bold weight.
  const instructionProbe = instruction && (
    <span
      ref={instructionProbeRef}
      className="sprobe sinstr-probe"
      aria-hidden="true"
    >
      {instructionLabel}
    </span>
  );
  // The full name and working label, measured for the pill's width.
  const profileProbes = (probedName !== undefined ||
    segmentShown ||
    insertsNow) && (
    <>
      {insertsNow && (
        <span ref={insertProbeRef} className="sprobe" aria-hidden="true">
          {insertWord}
        </span>
      )}
      {probedName !== undefined && (
        <span ref={profileProbeRef} className="sprobe" aria-hidden="true">
          {probedName}
        </span>
      )}
      <span ref={labelProbeRef} className="sprobe" aria-hidden="true">
        {workLabel}
      </span>
      {textName && (
        <span
          ref={textNameProbeRef}
          className="sprobe splane-probe"
          aria-hidden="true"
        >
          {textName}
        </span>
      )}
      {textMore && (
        <span
          ref={textMoreProbeRef}
          className="sprobe splane-probe"
          aria-hidden="true"
        >
          {textMore}
        </span>
      )}
      {waitingText && (
        <span
          ref={waitingProbeRef}
          className="sprobe skeys-probe"
          aria-hidden="true"
        >
          {waitingText}
        </span>
      )}
      {textPiecesShown && (
        <>
          <span
            ref={textCountProbeRef}
            className="sprobe stxt-probe"
            aria-hidden="true"
          >
            {textCountText}
          </span>
          <span
            ref={textLengthProbeRef}
            className="sprobe stxt-probe"
            aria-hidden="true"
          >
            {`· ${textLengthText}`}
          </span>
        </>
      )}
      {dictationPiecesGlyph && (
        <>
          <span
            ref={piecesCountProbeRef}
            className="sprobe sclip-probe"
            aria-hidden="true"
          >
            {piecesCountText}
          </span>
          <span
            ref={piecesLengthProbeRef}
            className="sprobe sclip-probe"
            aria-hidden="true"
          >
            {`· ${piecesLengthText}`}
          </span>
        </>
      )}
    </>
  );

  // dot (left) | waveform (center) | timer + cancel (right) — same structure for
  // pill & panel, so the Live morph is a pure width change. DanyWhere: from two
  // profiles on, the dictation's profile follows the waveform.
  const listeningRow = (
    showTimer: boolean,
    showCancel: boolean,
    layout: PillLayout,
  ) => (
    <div className="sbase">
      <div className="sbase-l">
        <span className={`sdot ${captureReady ? "ready" : "arming"}`} />
      </div>
      {segmentShown ? (
        <div className="scenter">
          {waveform}
          {profileSegment(layout)}
        </div>
      ) : (
        waveform
      )}
      <div className="sbase-r">
        {showTimer && <span className="stimer">{fmtTime(elapsed)}</span>}
        {insertBtn}
        {showCancel && cancelBtn}
      </div>
    </div>
  );

  // DanyWhere: the row while the recording takes a spoken instruction: the
  // dot (left); the instruction's glyph and label, the waveform, the
  // profile and the check mark once the text is transcribed (center); timer
  // and cancel (right). As sketched in the sidecar's qa note
  // 2026-11-26_1720_nachbearbeitung-gesprochene-anweisung.
  const instructionRow = (
    showTimer: boolean,
    textReady: boolean,
    layout: PillLayout,
  ) => (
    <div className="sbase sinstr">
      <div className="sbase-l">
        <span className={`sdot ${captureReady ? "ready" : "arming"}`} />
      </div>
      <div className="scenter">
        <svg className="sinstr-glyph" viewBox="0 0 16 16" aria-hidden="true">
          <path
            d="M3 2.5h10A1.5 1.5 0 0 1 14.5 4v6A1.5 1.5 0 0 1 13 11.5H7l-3.5 3v-3H3A1.5 1.5 0 0 1 1.5 10V4A1.5 1.5 0 0 1 3 2.5Z"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinejoin="round"
          />
        </svg>
        <span
          className="sinstr-label"
          style={labelCut(layout, instructionLabelWidth)}
        >
          {instructionLabel}
        </span>
        {waveform}
        {profileSegment(layout)}
        <svg
          className={`sready ${textReady ? "on" : ""}`}
          viewBox="0 0 16 16"
          role="img"
          aria-label={t("overlay.textReady")}
          aria-hidden={!textReady}
        >
          <path
            d="M3.5 8.5l3 3 6-7"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </div>
      <div className="sbase-r">
        {showTimer && <span className="stimer">{fmtTime(elapsed)}</span>}
        {insertBtn}
        {cancelBtn}
      </div>
    </div>
  );

  // spinner (left) | label (center) | cancel (right) — same 3-zone grid as the
  // listening row, so the label is centered. DanyWhere: from two profiles on,
  // the dictation's profile follows the label.
  const workingRow = (
    label: string,
    showCancel: boolean,
    layout: PillLayout,
  ) => (
    <div className={`sbase ${insertsNow ? "inserts" : ""}`}>
      <div className="sbase-l">
        <span className="sspinner" />
      </div>
      {segmentShown ? (
        <div className="scenter">
          <span
            className="swork-label"
            style={labelCut(layout, workLabelWidth)}
          >
            {label}
          </span>
          {profileSegment(layout)}
        </div>
      ) : (
        <span className="swork-label" style={labelCut(layout, workLabelWidth)}>
          {label}
        </span>
      )}
      <div className="sbase-r">
        {insertNowBtn}
        {showCancel && cancelBtn}
      </div>
    </div>
  );

  const noticeRow = (
    <div className="sbase snotice">
      <NoticeBadgeIcon className="nglyph" />
      <span className="nlabel">{noticeTitle}</span>
    </div>
  );
  const noticeProbe = shownNotice && (
    <span ref={noticeProbeRef} className="nlabel nprobe" aria-hidden="true">
      {noticeTitle}
    </span>
  );
  const noticeClass = shownNotice ? `cnotice level-${shownNotice.level}` : "";
  const dismissNotice = shownNotice
    ? () => commands.dismissOverlayNotice()
    : undefined;

  // ---- Live overlay: a pill that sculpts open into a panel ----
  const liveNotice = state === "live_notice" ? shownNotice : null;
  if (state === "streaming" || liveNotice) {
    const hasText =
      streamText.committed.length > 0 || streamText.tentative.length > 0;
    const working = !liveNotice && phase === "working";
    // A notice keeps the transcript; with none, the panel explains the notice.
    const noticeText =
      liveNotice && !hasText
        ? (noticeDisplay(liveNotice.code).explanation?.(t, liveNotice.detail) ??
          liveNotice.detail)
        : null;
    // While listening, a slow model load opens the panel with a notice where the
    // text would be, so speech that isn't transcribing yet doesn't look ignored.
    const loadingNotice = !liveNotice && modelLoadSlow && !working && !hasText;
    // Keep the panel open whenever there's text — even while finalizing — so the
    // transcript stays put under a working spinner instead of collapsing and
    // squishing the text mid-stream. Only fall back to the small working pill
    // when there was no text to preserve.
    // DanyWhere: the instruction as heard, under the text gone grey; it is
    // transcribed only at the end, so the line comes with post-processing.
    const instructionLine =
      !liveNotice && instruction?.heard
        ? t("overlay.instructionLine", { text: instruction.heard })
        : null;
    const open = liveNotice
      ? hasText || !!noticeText
      : hasText ||
        loadingNotice ||
        (loadNoticeShown && !working) ||
        instructionLine !== null;
    const collapsed = working && !hasText;
    // DanyWhere: the pill grows with the dictation's profile; the open panel
    // keeps its width.
    const liveInstruction = !liveNotice && !working && recordsInstruction;
    const liveLayout = working
      ? workingPill(workLabelWidth, profileNameWidth, segmentParts, true)
      : liveInstruction
        ? instructionPill(
            instructionLabelWidth,
            profileNameWidth,
            segmentParts,
            true,
          )
        : recordingPill(profileNameWidth, segmentParts, true);
    const liveStyle =
      liveNotice && !open
        ? { width: noticeWidth }
        : (segmentShown || liveInstruction || insertsNow) &&
            !liveNotice &&
            !open
          ? { width: liveLayout.width }
          : undefined;

    return (
      <div dir={direction} className={`ov-stage ${position}`}>
        {noticeProbe}
        {profileProbes}
        {instructionProbe}
        <div
          key={session}
          className={`scard ${open ? "open" : ""} ${collapsed ? "working" : ""} ${
            isVisible ? "" : "leaving"
          } ${noticeClass} ${lockedClass}`}
          style={hintLines ? undefined : liveStyle}
          onClick={dismissNotice}
        >
          <div className="stext">
            <div className="stext-clip">
              <div
                className={`stext-cap ${overflowing ? "overflowing" : ""}`}
                ref={capRef}
                onScroll={handleStreamScroll}
              >
                <p
                  className={
                    [
                      recordsInstruction && !liveNotice ? "dimmed" : "",
                      // DanyWhere: a source that confirms while it records
                      // gets its tentative text drawn paler.
                      streamText.confirms_while_recording ? "confirming" : "",
                    ]
                      .filter(Boolean)
                      .join(" ") || undefined
                  }
                >
                  {loadingNotice && (
                    <span className="sloading">
                      {t("overlay.loadingModel")}
                    </span>
                  )}
                  {noticeText && <span className="ndetail">{noticeText}</span>}
                  <span className="committed">
                    {streamText.committed ? streamText.committed + " " : ""}
                  </span>
                  <span className="tentative">{streamText.tentative}</span>
                  {/* Drop the blinking caret once finalizing — it's no longer
                      capturing, and a static spinner conveys the work. */}
                  {!working &&
                    !loadingNotice &&
                    !liveNotice &&
                    !recordsInstruction && <span className="scaret" />}
                  {instructionLine && (
                    <span className="sinstr-line">{instructionLine}</span>
                  )}
                </p>
              </div>
            </div>
          </div>
          {liveNotice
            ? noticeRow
            : working
              ? workingRow(workLabel, true, liveLayout)
              : instruction
                ? instructionRow(open, instruction.textReady, liveLayout)
                : listeningRow(open, true, liveLayout)}
          {hintLines}
        </div>
      </div>
    );
  }

  // ---- Clipboard, ready and not-ready notices (`ReadyNotice.tsx`).
  if (state === "clipboard" || state === "ready" || state === "not_ready") {
    const pasteKeys = navigator.platform.toLowerCase().includes("mac")
      ? "⌘V"
      : "Ctrl+V";
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <ReadyNotice
          state={state}
          pasteKeys={pasteKeys}
          insertKeys={insertKeys}
          t={t}
        />
      </div>
    );
  }

  // ---- DanyWhere: "Switch Profile" with no other profile to switch to
  // (`danywhere_core::app_keys::switch_to_next`).
  if (state === "one_profile") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <LabelPill label={t("overlay.onlyOneProfile")} />
      </div>
    );
  }

  // ---- DanyWhere: a shortcut of the collected context: what it added or
  // removed, or why nothing was taken, in the key hint's pill, since its
  // sentences are as long.
  if (state === "collected") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <KeyHintPill
          label={
            collected ? collectedNoticeText(collected, t, i18n.language) : ""
          }
        />
      </div>
    );
  }

  // ---- DanyWhere: the same with "Undo", for as long as it works.
  if (state === "collected_undo") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <UndoPill
          label={
            collected ? collectedNoticeText(collected, t, i18n.language) : ""
          }
          onUndo={
            removal === null
              ? null
              : () => {
                  // Once; the overlay says next what came of it.
                  setRemoval(null);
                  void commands.bringBackFromOverlay(removal);
                }
          }
        />
      </div>
    );
  }

  // ---- DanyWhere: why a press of a shortcut came to nothing: held too
  // short, or a program run as administrator in front (`key_hints`).
  if (state === "key_hint") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        <KeyHintPill label={keyHint ? keyHintText(keyHint, t) : ""} />
      </div>
    );
  }

  // ---- DanyWhere: the state the workflow is in, as long as it applies, or
  // for a moment that rest applies again (`danywhere_core::circle_sign`).
  if (state === "circle") {
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        {circle && <CirclePill sign={circle} />}
      </div>
    );
  }

  // ---- DanyWhere: profile notice, after a switch in the sidebar or the tray
  // or the shortcut of choosing the profile by application: the switch's
  // glyph (the dot without assignments) and the profile's name, as wide as
  // they are.
  if (state === "profile") {
    const { width, nameMax } = profileNoticeLayout(profileNameWidth);
    return (
      <div
        dir={direction}
        className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
      >
        {profileProbes}
        <div className="scard compact" style={{ width }}>
          <div className="sbase snotice">
            {glyphElement(
              profileGlyph(noticeProfile?.mode ?? "none", "notice"),
            )}
            <span className="nlabel" style={{ maxWidth: nameMax }}>
              {probedName}
            </span>
          </div>
        </div>
      </div>
    );
  }

  // ---- Minimal overlay: exactly one row at a time — waveform (recording), or a
  // spinner + label (transcribing / processing). Never both. The pill animates its
  // width between them; the cancel button is in both rows so it stays put.
  const working = state === "transcribing" || state === "processing";
  // DanyWhere: the pill grows with the dictation's profile and bubble, and
  // with the instruction's label while it records one.
  const compactInstruction = !working && recordsInstruction;
  const compactLayout = working
    ? workingPill(workLabelWidth, profileNameWidth, segmentParts)
    : compactInstruction
      ? instructionPill(instructionLabelWidth, profileNameWidth, segmentParts)
      : recordingPill(profileNameWidth, segmentParts);

  return (
    <div
      dir={direction}
      className={`ov-stage ${position} ov-fade ${isVisible ? "show" : ""}`}
    >
      {noticeProbe}
      {profileProbes}
      {instructionProbe}
      <div
        className={`scard compact ${working && isVisible ? "cworking" : ""} ${noticeClass} ${lockedClass}`}
        style={
          shownNotice
            ? { width: noticeWidth }
            : (segmentShown || compactInstruction || insertsNow) && !hintLines
              ? { width: compactLayout.width }
              : undefined
        }
        onClick={dismissNotice}
      >
        {shownNotice
          ? noticeRow
          : working
            ? workingRow(workLabel, true, compactLayout)
            : instruction
              ? instructionRow(false, instruction.textReady, compactLayout)
              : listeningRow(false, true, compactLayout)}
        {hintLines}
      </div>
    </div>
  );
};

export default RecordingOverlay;
