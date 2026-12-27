/**
 * Keeps the last results of a slow piece of work by what they were made
 * from. One still under way is shared; one that failed is made again.
 */
export function lastOnes<T>(most: number) {
  const kept = new Map<string, Promise<T>>();
  return (from: string, make: () => Promise<T>): Promise<T> => {
    const result = kept.get(from) ?? make();
    // The one asked for last goes last.
    kept.delete(from);
    kept.set(from, result);
    result.catch(() => {
      if (kept.get(from) === result) kept.delete(from);
    });
    for (const oldest of kept.keys()) {
      if (kept.size <= most) break;
      kept.delete(oldest);
    }
    return result;
  };
}
