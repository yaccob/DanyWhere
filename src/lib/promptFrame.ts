// DanyWhere: whether a prompt still carries what DanyWhere's fixed form of a
// request now says itself. The rule is the one in
// `src-tauri/crates/danywhere-core/src/prompt_frame.rs` (`has_old_parts`): a
// prompt with `${output}` or `<transcript>` tags. The word "transcript"
// alone is fine.
export const hasOldParts = (prompt: string): boolean => {
  const lower = prompt.toLowerCase();
  return (
    prompt.includes("${output}") ||
    lower.includes("<transcript>") ||
    lower.includes("</transcript>")
  );
};
