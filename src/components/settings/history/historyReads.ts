// DanyWhere: what is told of History while a query of it is being read.
// The answer is as old as the moment the database was read, and what came
// back, went, was dictated or changed since, or got or lost its star, was
// told in between. One rule for all of it: what was told holds, not the
// older answer. Nothing is asked again for it; each answer is brought up to
// date with what its own reading was told (`HistoryRead.page`).
import type { HistoryEntry } from "@/bindings";

/** What a query of the lists answers. */
type Answer = { entries: HistoryEntry[]; has_more: boolean };

/** An answer as it holds now, and the lowest id it reaches down to:
 * infinity where it has none. */
export type CurrentPage = {
  entries: HistoryEntry[];
  hasMore: boolean;
  downTo: number;
};

type Order = (a: HistoryEntry, b: HistoryEntry) => number;

/** Newest first, by id, as the backend pages the list and a search. */
export const byId: Order = (a, b) => b.id - a.id;

/** Newest first, by time, as the backend hands over one window's entries. */
export const byTime: Order = (a, b) => b.timestamp - a.timestamp || b.id - a.id;

/** `list` with the entries of `more` it doesn't hold yet; the ones it holds
 * were kept up to date in it. */
export const joined = (
  list: HistoryEntry[],
  more: HistoryEntry[],
): HistoryEntry[] => {
  const held = new Set(list.map(({ id }) => id));
  return [...list, ...more.filter(({ id }) => !held.has(id))].sort(byId);
};

/** `list` with the star of entry `id` as `saved` says; the same list where
 * that changes nothing. */
export const withStar = (
  list: HistoryEntry[],
  id: number,
  saved: boolean,
): HistoryEntry[] =>
  list.some((entry) => entry.id === id && entry.saved !== saved)
    ? list.map((entry) => (entry.id === id ? { ...entry, saved } : entry))
    : list;

/** One query from its asking to its answer. */
export class HistoryRead {
  private readonly entries = new Map<number, HistoryEntry>();
  private readonly stars = new Map<number, boolean>();
  private readonly checks = new Map<number, boolean>();

  constructor(
    private readonly gone: ReadonlySet<number>,
    /** Ends the reading; nothing is told to it any more. */
    readonly end: () => void,
  ) {}

  tellEntry(entry: HistoryEntry): void {
    this.entries.set(entry.id, entry);
    this.stars.delete(entry.id);
  }

  tellStar(id: number, saved: boolean): void {
    this.stars.set(id, saved);
  }

  tellMatch(id: number, matches: boolean): void {
    this.checks.set(id, matches);
  }

  /** Whether an entry matches the search, as far as that was checked
   * meanwhile. */
  readonly matches = ({ id }: HistoryEntry): boolean | undefined =>
    this.checks.get(id);

  private now(entry: HistoryEntry): HistoryEntry {
    const told = this.entries.get(entry.id) ?? entry;
    const saved = this.stars.get(entry.id) ?? told.saved;
    return saved === told.saved ? told : { ...told, saved };
  }

  /** The answer to the query for at most `size` entries below `cursor`, as
   * it holds now. `belongs` says of an entry whether the query finds it;
   * where it doesn't know, the answer's own stays and another one waits.
   * One told of from below the answer comes with its own page, and where
   * many came back the page stays a page: the rest is read with the next. */
  page(
    { entries, has_more }: Answer,
    {
      cursor = Infinity,
      size = Infinity,
      belongs = () => true,
      order = byId,
    }: {
      cursor?: number;
      size?: number;
      belongs?: (entry: HistoryEntry) => boolean | undefined;
      order?: Order;
    } = {},
  ): CurrentPage {
    const answered = new Set(entries.map(({ id }) => id));
    const lowest = entries.reduce((low, { id }) => Math.min(low, id), Infinity);
    const stay = entries
      .filter(({ id }) => !this.gone.has(id))
      .map((entry) => this.now(entry))
      .filter((entry) => belongs(entry) !== false);
    const join = [...this.entries.values()]
      .filter(
        ({ id }) =>
          !answered.has(id) &&
          !this.gone.has(id) &&
          id < cursor &&
          (!has_more || id > lowest),
      )
      .map((entry) => this.now(entry))
      .filter((entry) => belongs(entry) === true);
    const all = join.length > 0 ? [...stay, ...join].sort(order) : stay;
    if (all.length > size) {
      const first = all.slice(0, size);
      return { entries: first, hasMore: true, downTo: first[size - 1].id };
    }
    return {
      entries: all,
      hasMore: has_more,
      downTo: join.reduce((low, { id }) => Math.min(low, id), lowest),
    };
  }
}

/** What is told of History while its page is open, handed to every query
 * under way. */
export class HistoryNews {
  /** The entries deleted, or about to be, that didn't come back. */
  readonly gone = new Set<number>();
  private readonly reads = new Set<HistoryRead>();

  /** To be called before the query is asked. */
  begin(): HistoryRead {
    const read: HistoryRead = new HistoryRead(this.gone, () => {
      this.reads.delete(read);
    });
    this.reads.add(read);
    return read;
  }

  /** An entry is new or came back; whether it had been deleted. */
  added(entry: HistoryEntry): boolean {
    this.changed(entry);
    return this.gone.delete(entry.id);
  }

  changed(entry: HistoryEntry): void {
    for (const read of this.reads) read.tellEntry(entry);
  }

  starred(id: number, saved: boolean): void {
    for (const read of this.reads) read.tellStar(id, saved);
  }

  /** Whether entry `id` matches the search shown. */
  checked(id: number, matches: boolean): void {
    for (const read of this.reads) read.tellMatch(id, matches);
  }
}

/** The entries whose check against the search is still to come or under way,
 * each as it is by then: the search takes it in as it is now, not as it was
 * when the check was asked for. */
export class ChecksToCome {
  private readonly entries = new Map<
    number,
    { entry: HistoryEntry | undefined; checks: number }
  >();

  /** One more check of entry `id`; `entry` where the page has it. */
  add(id: number, entry: HistoryEntry | undefined): void {
    const before = this.entries.get(id);
    this.entries.set(id, {
      entry: entry ?? before?.entry,
      checks: (before?.checks ?? 0) + 1,
    });
  }

  done(id: number): void {
    const held = this.entries.get(id);
    if (!held) return;
    held.checks -= 1;
    if (held.checks === 0) this.entries.delete(id);
  }

  changed(entry: HistoryEntry): void {
    const held = this.entries.get(entry.id);
    if (held) held.entry = entry;
  }

  starred(id: number, saved: boolean): void {
    const held = this.entries.get(id);
    if (held?.entry) held.entry = { ...held.entry, saved };
  }

  entryOf(id: number): HistoryEntry | undefined {
    return this.entries.get(id)?.entry;
  }
}
