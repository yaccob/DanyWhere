import type { ProblemReport, ReportField } from "@/bindings";

/**
 * DanyWhere: what "Report a Problem" sends out with the lines `leftOut`
 * taken out: the text the preview shows and "Copy" puts on the clipboard,
 * and the issue form's address. Both are joined here, the one place, from
 * the lines the core made (`danywhere_core::problem_report`): each line's
 * `text` with a line break, its `query` after the form's address with `&`.
 * Nothing is asked of the backend, so a line taken out is out of both at
 * once.
 */
export const reportOut = (
  report: ProblemReport,
  leftOut: ReadonlySet<ReportField>,
): { text: string; address: string } => {
  const kept = report.lines.filter((line) => !leftOut.has(line.field));
  return {
    text: kept.map((line) => line.text).join("\n"),
    address:
      report.form_address + kept.map((line) => `&${line.query}`).join(""),
  };
};

/** The lines out before the person chooses (the GPU's name). */
export const outAtFirst = (report: ProblemReport): Set<ReportField> =>
  new Set(
    report.lines.filter((line) => !line.included).map((line) => line.field),
  );
