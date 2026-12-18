/**
 * Which DanyWhere release a bundled release-note file belongs to, and in
 * which language it is written.
 *
 * DanyWhere's notes are `danywhere-<version>.md` in English, the fallback for
 * every language, plus optional translations `danywhere-<version>.<language>.md`
 * named by the app's language codes (`de`, `zh-TW`, ...). A file named only by
 * a version, as Handy named its notes, is never DanyWhere's news.
 */
export interface ReleaseNoteFile {
  version: string;
  /** The translation's language code, or null for the English file. */
  language: string | null;
}

const RELEASE_NOTE_FILE =
  /release-notes\/danywhere-(\d+\.\d+\.\d+)(?:\.([A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8})?))?\.md$/;

export const parseReleaseNotePath = (path: string): ReleaseNoteFile | null => {
  const match = path.match(RELEASE_NOTE_FILE);
  return match ? { version: match[1], language: match[2] ?? null } : null;
};

/**
 * One version's note for the app's language: the translation for exactly that
 * language, else for its base language (`zh-TW` → `zh`, `de-AT` → `de`), else
 * the English file (key ""). Null when the version has no English file and no
 * matching translation.
 */
export const pickReleaseNoteMarkdown = (
  byLanguage: Readonly<Record<string, string>>,
  language: string,
): string | null => {
  const wanted = language.trim().toLowerCase();
  const find = (code: string) =>
    Object.entries(byLanguage).find(
      ([key]) => key !== "" && key.toLowerCase() === code,
    )?.[1];

  if (wanted) {
    const exact = find(wanted);
    if (exact !== undefined) return exact;
    const base = wanted.split("-")[0];
    const baseNote = base !== wanted ? find(base) : undefined;
    if (baseNote !== undefined) return baseNote;
  }
  return byLanguage[""] ?? null;
};

/** One version's notes as the backend's rules read them (`VersionNotes`). */
export interface BundledVersionNotes {
  version: string;
  /** The release's day, `2026-12-16`; empty where none is known. */
  date: string;
  /** The notes by language code, English as `en`. */
  notes: Record<string, string>;
}

const versionParts = (version: string) =>
  version.split(".").map((part) => Number(part));

/**
 * The notes inside the program as versions, newest first: each file of
 * DanyWhere's (`modules`, by path) under its version and language, English
 * as `en`, with the day `dates` names for the version. For the news after
 * an update (`get_news_after_update`), which needs no network.
 */
export const versionNotesOf = (
  modules: Readonly<Record<string, string>>,
  dates: Readonly<Record<string, string>>,
): BundledVersionNotes[] => {
  const byVersion = new Map<string, Record<string, string>>();
  for (const [path, markdown] of Object.entries(modules)) {
    const file = parseReleaseNotePath(path);
    if (!file) continue;
    const notes = byVersion.get(file.version) ?? {};
    notes[file.language ?? "en"] = markdown;
    byVersion.set(file.version, notes);
  }
  return Array.from(byVersion.entries())
    .sort(([a], [b]) => {
      const [pa, pb] = [versionParts(a), versionParts(b)];
      for (let index = 0; index < 3; index += 1) {
        if (pa[index] !== pb[index]) return pb[index] - pa[index];
      }
      return 0;
    })
    .map(([version, notes]) => ({
      version,
      date: dates[version] ?? "",
      notes,
    }));
};
