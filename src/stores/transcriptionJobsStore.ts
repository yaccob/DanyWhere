import { create } from "zustand";
import { commands, events, type TranscriptionJobStatus } from "@/bindings";
import i18n from "@/i18n";
import { thisWindow } from "@/lib/thisWindow";
import { notify } from "@/stores/noticeStore";

export type ActiveJobStatus = Extract<
  TranscriptionJobStatus,
  { state: "queued" } | { state: "running" } | { state: "post_processing" }
>;

export const isActive = (
  status: TranscriptionJobStatus,
): status is ActiveJobStatus =>
  status.state === "queued" ||
  status.state === "running" ||
  status.state === "post_processing";

// Background transcriptions (files, and History entries transcribed or
// post-processed again), keyed by History entry id. Only unfinished jobs are
// kept.
interface TranscriptionJobsStore {
  jobs: Record<number, ActiveJobStatus>;
  initialized: boolean;
  initialize: () => Promise<void>;
}

export const useTranscriptionJobsStore = create<TranscriptionJobsStore>()(
  (set, get) => ({
    jobs: {},
    initialized: false,

    initialize: async () => {
      if (get().initialized) return;
      set({ initialized: true });

      // DanyWhere: the entries heard of before the jobs under way were read.
      const heard = new Set<number>();
      await events.transcriptionJob.listen(({ payload }) => {
        const { entry_id: entryId, status } = payload;
        heard.add(entryId);
        set((state) => {
          const jobs = { ...state.jobs };
          if (isActive(status)) {
            jobs[entryId] = status;
          } else {
            delete jobs[entryId];
          }
          return { jobs };
        });
        if (status.state === "failed") {
          console.error(`Transcription of entry ${entryId} failed:`, status);
        }
        // DanyWhere: ✨ came back with the top version's text, so the entry
        // has no new version; without this nothing visible would happen. Said
        // once, in the window with History.
        if (status.state === "unchanged" && thisWindow() === "main") {
          notify({
            cause: "person",
            title: i18n.t("settings.history.versions.unchanged"),
            level: "warning",
          });
        }
        // DanyWhere: ✨ was for a version that is gone: nothing went out.
        if (status.state === "version_gone" && thisWindow() === "main") {
          notify({
            cause: "person",
            title: i18n.t("settings.history.versions.gone"),
            level: "warning",
          });
        }
      });
      // DanyWhere: the jobs that began before this window opened. What was
      // told of an entry meanwhile is newer than this answer.
      try {
        const underWay = await commands.getTranscriptionJobs();
        set((state) => ({
          jobs: {
            ...Object.fromEntries(
              underWay
                .filter(({ entry_id }) => !heard.has(entry_id))
                .map(({ entry_id, status }) => [entry_id, status]),
            ),
            ...state.jobs,
          },
        }));
      } catch (error) {
        console.error("Failed to read the background jobs under way:", error);
      }
    },
  }),
);

const hasJobs = (state: TranscriptionJobsStore) =>
  Object.keys(state.jobs).length > 0;

// While a background transcription runs, the model can't be switched,
// unloaded or deleted, so one transcript is never written by two models.
export const useModelsLocked = () => useTranscriptionJobsStore(hasJobs);

// The same, read once outside React.
export const areModelsLocked = () =>
  hasJobs(useTranscriptionJobsStore.getState());
