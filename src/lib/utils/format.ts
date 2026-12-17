/** Bytes in a megabyte (MiB), as model sizes and download speeds count them. */
export const BYTES_PER_MB = 1024 * 1024;

/** From here on a size is told in GB: no size needs a thousands separator,
 * which reads as a decimal mark in many languages ("1,000 MB" in German).
 * Just below 1000, so that nothing rounds up to "1000 MB". */
const GB_FROM_MB = 999.5;

/** At most this many fraction digits, as many as shown. */
const digits = (fraction: number) => ({
  minimumFractionDigits: fraction,
  maximumFractionDigits: fraction,
});

/**
 * A model's or a download's size in the app's language (`language`, the
 * i18n language, never the system's locale); `null` for a size that isn't
 * known. Components take `useModelSize`, which also says "unknown".
 */
export const formatModelSize = (
  sizeMb: number | null | undefined,
  language: string,
): string | null => {
  if (!sizeMb || !Number.isFinite(sizeMb) || sizeMb <= 0) return null;

  if (sizeMb >= GB_FROM_MB) {
    const sizeGb = sizeMb / 1024;
    const fraction = sizeGb >= 10 ? 0 : sizeGb < 1 ? 2 : 1;
    return `${new Intl.NumberFormat(language, digits(fraction)).format(sizeGb)} GB`;
  }

  const fraction = sizeMb >= 100 ? 0 : 1;
  return `${new Intl.NumberFormat(language, digits(fraction)).format(sizeMb)} MB`;
};

/** A download's speed in MB per second, with one decimal, in the app's
 * language. */
export const formatDownloadSpeed = (
  mbPerSec: number,
  language: string,
): string => new Intl.NumberFormat(language, digits(1)).format(mbPerSec);
