# Contributing to DanyWhere

DanyWhere is an independent project, maintained by one person in their spare time. It began as a fork of Handy (see [Origin and thanks](README.md#origin-and-thanks)) and has gone its own way since; bug reports, ideas and pull requests for DanyWhere belong in this repository. They are welcome, but there is no promise of a quick answer or of a merge.

## Reporting a bug

1. Search the [existing issues](https://github.com/yaccob/DanyWhere/issues), including closed ones.
2. Open an issue with the bug report template. Include the DanyWhere version, your system (macOS with its Mac model, Windows or your Linux distribution and desktop), whether DanyWhere has the Accessibility permission on a Mac, and the log (**Application Settings → Storage → Log Directory** shows where it is). Remove private dictated text from logs before posting them.

Ideas and questions are welcome as ordinary issues.

## Pull requests

- Open an issue first for anything larger than a small fix, so we can agree on the approach.
- One fix or feature per pull request.
- Behavior changes come with tests. Unit tests live next to the code (`#[cfg(test)] mod tests` in Rust, `*.test.ts` in the frontend).
- Before submitting, run:

  ```bash
  bun run lint
  bun run format:check
  bun run check:translations
  (cd src-tauri && cargo test --lib)
  ```

- Use [conventional commit](https://www.conventionalcommits.org/) messages (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`) and say why a change is needed, not only what it does.
- Contributions made with AI assistance are fine; say so in the pull request.

Build instructions are in [BUILD.md](BUILD.md); [AGENTS.md](AGENTS.md) gives an overview of the code base.

## Translations

User-facing text comes from the locale files in `src/i18n/locales/`, and every one of them is maintained here. [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md) explains how to correct a translation or add a language.

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
