# Translating DanyWhere

Thank you for helping translate DanyWhere. Every text of the app, in every language, is maintained in this repository; a correction or a new language is a pull request here (see [CONTRIBUTING.md](CONTRIBUTING.md)).

This guide covers the app's interface. The [user manual](docs/manual/) has a guide of its own: [docs/manual/STYLE.md](docs/manual/STYLE.md).

## Where the texts are

```
src/i18n/
├── languages.ts             # the languages the app offers, with their names
└── locales/
    ├── en/translation.json  # English, the source
    ├── de/translation.json
    └── …                    # one folder per language, named by its code
```

The app offers every language that has a folder here and an entry in `src/i18n/languages.ts`. See [the locale folders](src/i18n/locales) for the current list.

## Correcting a translation

1. Edit the value in `src/i18n/locales/<code>/translation.json`. Change only values, never keys.
2. Run the checks below.
3. Open a pull request that says what you changed and why, in a sentence or two.

## Adding a language

1. Create `src/i18n/locales/<code>/translation.json` with **every** key of the English file, all of them translated. Use the [ISO 639-1](https://en.wikipedia.org/wiki/List_of_ISO_639-1_codes) code, with a region only where the written language differs (`zh-TW`).
2. Add the language to `LANGUAGE_METADATA` in `src/i18n/languages.ts`, with its English and native name; a right-to-left language also gets `direction: "rtl"`.
3. Run the checks below, then start the app with `bun run tauri dev`, choose the language under **Application Settings → General**, and look through the pages.

A language comes with all of the app's texts: a partly translated file fails the checks, because the app would show a mix of two languages.

## The checks

```bash
bun run check:translations      # every locale has exactly the English keys and keeps their placeholders
bun src/i18n/locales.test.ts    # every language has its folder and its entry
bun src/i18n/plurals.test.ts    # every counted text has the plural forms its language needs
bun src/i18n/productName.test.ts # no text names Handy, except the About page's few about it
bun src/i18n/providerQuotes.test.ts # a provider's name in a sentence stands in your language's quotation marks
```

## Rules for the texts

- **Keep the placeholders** such as `{{error}}`, `{{model}}` or `{{count}}` exactly as they are, and markup such as `<guide>…</guide>`, so the app can fill them in. A plural form may write out its number instead of `{{count}}` only where it stands for that one number in your language (German `_one`: 1 alone); a form that also stands for other numbers keeps `{{count}}` (Russian `_one` is also used for 21, Slovenian `_two` also for 102).
- **Plurals:** a counted text has a key per plural form, for example `…_one` and `…_other`. English carries all six forms (`_zero`, `_one`, `_two`, `_few`, `_many`, `_other`), so give every form your language needs by the [Unicode plural rules](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html): Polish, Russian and Ukrainian need `_few` and `_many`, Arabic all six, Slovenian `_two` and `_few`.
- **The product name** is "DanyWhere" in every language; write it as the other texts in your file do (Danish and Swedish add the genitive "s", most languages leave it as it is). Only the About page's texts about the app DanyWhere began as name "Handy", on purpose; `bun src/i18n/productName.test.ts` fails on "Handy" anywhere else. Don't translate other names either (Whisper, OpenRouter, ggml).
- **A provider's name in a sentence** stands in your language's quotation marks (German „…“, French « … », Japanese 「…」; `tray.providerInSentence` shows yours): where the English text has “{{provider}}”-like marks, keep them in your language's form. Some texts get the name already quoted from the app; `bun src/i18n/providerQuotes.test.ts` names both kinds and fails where a text has the marks twice or not at all.
- **Address the reader as the app already does in your language** (for example "du" in German, "vous" in French), and keep texts short: many sit in narrow places such as buttons, the tray menu or the recording overlay.
- **Use your language's words for the keys**, as the other texts in your file do (German "Strg" and "Umschalt", French "Maj"); the macOS symbols (⌃ ⌥ ⇧ ⌘) stay as they are.
