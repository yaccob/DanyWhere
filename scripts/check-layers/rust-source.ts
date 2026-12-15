// scripts/check-layers/rust-source.ts — Rust source as the layer rules read it
//
// STUB: the scanner is not written yet.

export type SourceFile = { path: string; text: string };

export function blankRust(text: string): string {
  return text;
}

export function lineIndex(text: string): (offset: number) => number {
  return (offset) => text.slice(0, offset).split("\n").length;
}

export type ScannedFile = {
  path: string;
  rel: string;
  text: string;
  blanked: string;
  code: string;
  test: boolean;
  lines: number;
};

export function scanCrate(dir: string, sources: SourceFile[]): ScannedFile[] {
  return sources.map((source) => ({
    path: source.path,
    rel: source.path.startsWith(dir + "/")
      ? source.path.slice(dir.length + 1)
      : source.path,
    text: source.text,
    blanked: source.text,
    code: source.text,
    test: false,
    lines: source.text.split("\n").length,
  }));
}
