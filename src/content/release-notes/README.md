# Release Notes

Add user-facing release notes as Markdown files named by app version:

```text
src/content/release-notes/danywhere-0.2.0.md
```

Only files named `danywhere-<version>.md` and their translations are shown (see
`src/components/whats-new/releaseNoteFiles.ts`). `releaseNoteFiles.test.ts`
fails on any other file here but this README, and on an image folder in
`public/release-notes/` that no note uses.

`danywhere-<version>.md` is written in English and shown for every language
without a translation. A translation sits next to it as
`danywhere-<version>.<language>.md`, named by the app's language code from
`src/i18n/languages.ts` (e.g. `danywhere-0.2.0.de.md`, `danywhere-0.2.0.zh-TW.md`).
The dialog picks the translation for the app's language, then for its base
language (`zh-TW` falls back to `zh`), then the English file.
`releaseNoteFiles.test.ts` checks that every translation has its English file
and names a language the app offers.

The update modal shows the highest bundled release note newer than the
persisted `whats_new_last_seen_version` and not newer than the running app
version.

Keep these files focused on headline user-facing changes. Release notes support
paragraphs, headings, lists, links, code, quotes, separators, hard line breaks,
and local images under `/release-notes/...`. Raw HTML is ignored before
rendering.

Place image assets in `public/release-notes/{version}/` and reference them from
Markdown with absolute paths:

```md
![The History with two versions of a dictation](/release-notes/0.7.0/history-versions.webp)
```

## The notes before an update: `release-notes.json`

Every release carries `release-notes.json` beside `latest.json`: the notes of
every version in this folder, in every language, newest first, so that the app
can show what changed since its own version before it updates.
`scripts/release-notes-json.ts` builds and checks it; its header says how to
run it. Each version's `date` comes from `src/content/release-dates.json`:
when you add a version's note, add `"<version>": "<YYYY-MM-DD>"` there, the UTC
day it is published. Only the version being released may still be missing
there: it then takes the day GitHub published its release on, or today (UTC)
while the release is a draft, and the run says so; add the day afterwards, so
that a later build says the same. A listed day that isn't GitHub's only gives
a warning. An older version's note without a day, an empty note or one that
isn't UTF-8 stops the release before its draft is made or its packages
fetched. Notes of versions later than the one being released are left out.
