import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// Configuration. Another checkout's locales can be checked with
//   bun scripts/check-translations.ts <path to src/i18n/locales>
const LOCALES_DIR =
  import.meta.main && process.argv[2]
    ? path.resolve(process.argv[2])
    : path.join(__dirname, "..", "src", "i18n", "locales");
const REFERENCE_LANG = "en";

export type TranslationData = Record<string, unknown>;

export type PlaceholderProblem = {
  key: string;
  missing: string[];
  extra: string[];
};

// What a translation must carry over from its English source unchanged:
// i18next interpolations (`{{name}}`), nesting (`$t(key)`), the tags of
// `<Trans>` (`<0>`, `<keys/>`, `<guide>`) and of the prompt texts
// (`<transcript>`), and the literal `${output}` the user types into prompts.
const PLACEHOLDER_PATTERNS: [RegExp, (match: string) => string][] = [
  [/\{\{[^{}]*\}\}/g, (m) => `{{${m.slice(2, -2).trim()}}}`],
  [/\$t\([^()]*\)/g, (m) => m],
  [/\$\{[^{}]+\}/g, (m) => m],
  [/<\/?[\p{L}\p{N}_-]+\s*\/?>/gu, (m) => m.replace(/\s+/g, "")],
];

export function placeholdersOf(text: string): Set<string> {
  const found = new Set<string>();
  for (const [pattern, normalize] of PLACEHOLDER_PATTERNS) {
    for (const match of text.match(pattern) ?? []) found.add(normalize(match));
  }
  return found;
}

const PLURAL_FORMS = ["zero", "one", "two", "few", "many", "other"];
const PLURAL_KEY = new RegExp(`^(.+)_(${PLURAL_FORMS.join("|")})$`);
const COUNT = "{{count}}";
// Counts to ask the plural rules about: enough to see every integer a form
// stands for, the millions included (French, Spanish, Italian, Portuguese
// and Catalan have a form for them).
const SAMPLE_COUNTS = [
  ...Array.from({ length: 1101 }, (_, n) => n),
  10_000,
  100_000,
  1_000_000,
  2_000_000,
  10_000_000,
  1_000_000_000,
];

/**
 * How many of the sample counts show this form of a counted text in the
 * language: 0 for a form the language never uses, 1 for a form that stands
 * for one number alone (which may then spell it out instead of `{{count}}`).
 */
function countsShowingForm(
  lang: string,
  form: string,
  pickedByCode: boolean,
): number {
  // A text whose English has only `_one` and `_other` picks the form in code:
  // `_one` for 1, `_other` for every other count (see src/i18n/plurals.test.ts).
  if (pickedByCode) {
    return form === "one" ? 1 : form === "other" ? SAMPLE_COUNTS.length - 1 : 0;
  }
  let perForm = countsPerForm.get(lang);
  if (!perForm) {
    // i18next looks up `_zero` for the count 0 in every language first, and
    // the language's own plural rule for every other count.
    const rules = new Intl.PluralRules(lang);
    perForm = new Map();
    for (const n of SAMPLE_COUNTS) {
      const shown = n === 0 ? "zero" : rules.select(n);
      perForm.set(shown, (perForm.get(shown) ?? 0) + 1);
    }
    countsPerForm.set(lang, perForm);
  }
  return perForm.get(form) ?? 0;
}
const countsPerForm = new Map<string, Map<string, number>>();

function difference(a: Set<string>, b: Set<string>): string[] {
  return [...a].filter((item) => !b.has(item)).sort();
}

function leafTexts(obj: TranslationData, prefix = ""): Map<string, string> {
  const texts = new Map<string, string>();
  for (const [key, value] of Object.entries(obj)) {
    const keyPath = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string") {
      texts.set(keyPath, value);
    } else if (value && typeof value === "object" && !Array.isArray(value)) {
      for (const [k, v] of leafTexts(value as TranslationData, keyPath)) {
        texts.set(k, v);
      }
    }
  }
  return texts;
}

/**
 * Texts of `translation` whose placeholders differ from their English source.
 * A plain text has exactly the source's placeholders. A counted text
 * (`_zero` … `_other`) has its form's placeholders apart from `{{count}}`,
 * and `{{count}}` wherever the language shows that form for more than one
 * number; it shows no `{{count}}` when no English form does. Keys missing
 * from the translation are left to the key check.
 */
export function findPlaceholderProblems(
  reference: TranslationData,
  translation: TranslationData,
  lang: string,
): PlaceholderProblem[] {
  const source = leafTexts(reference);
  const translated = leafTexts(translation);

  const formsOf = new Map<string, Set<string>>();
  for (const key of source.keys()) {
    const match = key.match(PLURAL_KEY);
    if (!match) continue;
    const forms = formsOf.get(match[1]) ?? new Set<string>();
    forms.add(match[2]);
    formsOf.set(match[1], forms);
  }

  const problems: PlaceholderProblem[] = [];
  for (const [key, english] of source) {
    const text = translated.get(key);
    if (text === undefined) continue;
    const expected = placeholdersOf(english);
    const actual = placeholdersOf(text);

    const match = key.match(PLURAL_KEY);
    const forms = match ? formsOf.get(match[1]) : undefined;
    if (match && forms) {
      const [, base, form] = match;
      const englishShowsCount = [...forms].some((f) =>
        placeholdersOf(source.get(`${base}_${f}`) ?? "").has(COUNT),
      );
      const pickedByCode = PLURAL_FORMS.some((f) => !forms.has(f));
      expected.delete(COUNT);
      const hasCount = actual.delete(COUNT);
      if (englishShowsCount) {
        // A form for one number alone may spell it out or show it.
        if (!hasCount && countsShowingForm(lang, form, pickedByCode) > 1) {
          expected.add(COUNT);
        }
      } else if (hasCount) {
        actual.add(COUNT);
      }
    }

    const missing = difference(expected, actual);
    const extra = difference(actual, expected);
    if (missing.length > 0 || extra.length > 0) {
      problems.push({ key, missing, extra });
    }
  }
  return problems;
}

/**
 * Names the app gave up, per language, that no text may bring back: what
 * once was "Collected Context" ("Kontextablage") is "Pieces" ("Bausteine")
 * since 2026-12-16. The keys keep their old names; only the texts count.
 * German calls a key combination "Tastenkombination" everywhere, never
 * "Kürzel".
 */
export const RETIRED_NAMES: Record<string, RegExp[]> = {
  en: [/\bcollected context/i],
  de: [/kontextablage/i, /\bAblage\b/, /gesammelte[nrs]? Kontext/i, /Kürzel/],
};

export type RetiredName = { key: string; text: string };

/** Texts of `translation` in `lang` that use a name the app gave up. */
export function findRetiredNames(
  translation: TranslationData,
  lang: string,
): RetiredName[] {
  const names = RETIRED_NAMES[lang] ?? [];
  const found: RetiredName[] = [];
  for (const [key, text] of leafTexts(translation)) {
    if (names.some((name) => name.test(text))) found.push({ key, text });
  }
  return found;
}

interface ValidationResult {
  valid: boolean;
  missing: string[][];
  extra: string[][];
  placeholders: PlaceholderProblem[];
  retired: RetiredName[];
}

function getLanguages(): string[] {
  const entries = fs.readdirSync(LOCALES_DIR, { withFileTypes: true });
  return entries
    .filter((entry) => entry.isDirectory() && entry.name !== REFERENCE_LANG)
    .map((entry) => entry.name)
    .sort();
}

const LANGUAGES = getLanguages();

// Colors for terminal output
const colors: Record<string, string> = {
  reset: "\x1b[0m",
  red: "\x1b[31m",
  green: "\x1b[32m",
  yellow: "\x1b[33m",
  blue: "\x1b[34m",
};

function colorize(text: string, color: string): string {
  return `${colors[color]}${text}${colors.reset}`;
}

function getAllKeyPaths(
  obj: TranslationData,
  prefix: string[] = [],
): string[][] {
  let paths: string[][] = [];
  for (const key in obj) {
    if (!Object.hasOwn(obj, key)) continue;

    const currentPath = prefix.concat([key]);
    const value = obj[key];

    if (typeof value === "object" && value !== null && !Array.isArray(value)) {
      paths = paths.concat(
        getAllKeyPaths(value as TranslationData, currentPath),
      );
    } else {
      paths.push(currentPath);
    }
  }
  return paths;
}

function hasKeyPath(obj: TranslationData, keyPath: string[]): boolean {
  let current: unknown = obj;
  for (const key of keyPath) {
    if (
      typeof current !== "object" ||
      current === null ||
      (current as Record<string, unknown>)[key] === undefined
    ) {
      return false;
    }
    current = (current as Record<string, unknown>)[key];
  }
  return true;
}

function loadTranslationFile(lang: string): TranslationData | null {
  const filePath = path.join(LOCALES_DIR, lang, "translation.json");

  try {
    const content = fs.readFileSync(filePath, "utf8");
    return JSON.parse(content) as TranslationData;
  } catch (error) {
    console.error(colorize(`✗ Error loading ${lang}/translation.json:`, "red"));
    console.error(`  ${(error as Error).message}`);
    return null;
  }
}

function validateTranslations(): void {
  console.log(colorize("\n🌍 Translation Consistency Check\n", "blue"));

  // Load reference file
  console.log(`Loading reference language: ${REFERENCE_LANG}`);
  const referenceData = loadTranslationFile(REFERENCE_LANG);

  if (!referenceData) {
    console.error(
      colorize(`\n✗ Failed to load reference file (${REFERENCE_LANG})`, "red"),
    );
    process.exit(1);
  }

  // Get all key paths from reference
  const referenceKeyPaths = getAllKeyPaths(referenceData);
  console.log(`Reference has ${referenceKeyPaths.length} keys\n`);

  // Track validation results
  let hasErrors = false;
  const results: Record<string, ValidationResult> = {};

  // The reference may not bring back a retired name either.
  const referenceRetired = findRetiredNames(referenceData, REFERENCE_LANG);
  if (referenceRetired.length > 0) {
    hasErrors = true;
    console.log(
      colorize(
        `✗ ${REFERENCE_LANG.toUpperCase()}: ${referenceRetired.length} texts use a retired name:`,
        "red",
      ),
    );
    for (const { key, text } of referenceRetired) {
      console.log(`    - ${key}: ${text}`);
    }
    console.log("");
  }

  // Validate each language
  for (const lang of LANGUAGES) {
    const langData = loadTranslationFile(lang);

    if (!langData) {
      hasErrors = true;
      results[lang] = {
        valid: false,
        missing: [],
        extra: [],
        placeholders: [],
        retired: [],
      };
      continue;
    }

    // Find missing keys
    const missing = referenceKeyPaths.filter(
      (keyPath) => !hasKeyPath(langData, keyPath),
    );

    // Find extra keys (keys in language but not in reference)
    const langKeyPaths = getAllKeyPaths(langData);
    const extra = langKeyPaths.filter(
      (keyPath) => !hasKeyPath(referenceData, keyPath),
    );

    // Find texts whose placeholders differ from the reference
    const placeholders = findPlaceholderProblems(referenceData, langData, lang);

    // Find texts that bring back a name the app gave up
    const retired = findRetiredNames(langData, lang);

    results[lang] = {
      valid:
        missing.length === 0 &&
        extra.length === 0 &&
        placeholders.length === 0 &&
        retired.length === 0,
      missing,
      extra,
      placeholders,
      retired,
    };

    if (!results[lang].valid) {
      hasErrors = true;
    }
  }

  // Print results
  console.log(colorize("Results:", "blue"));
  console.log("─".repeat(60));

  for (const lang of LANGUAGES) {
    const result = results[lang];

    if (result.valid) {
      console.log(
        colorize(
          `✓ ${lang.toUpperCase()}: All keys present, placeholders kept`,
          "green",
        ),
      );
    } else {
      console.log(colorize(`✗ ${lang.toUpperCase()}: Issues found`, "red"));

      if (result.missing.length > 0) {
        console.log(
          colorize(`  Missing ${result.missing.length} keys:`, "yellow"),
        );
        result.missing.slice(0, 10).forEach((keyPath) => {
          console.log(`    - ${keyPath.join(".")}`);
        });
        if (result.missing.length > 10) {
          console.log(
            colorize(
              `    ... and ${result.missing.length - 10} more`,
              "yellow",
            ),
          );
        }
      }

      if (result.extra.length > 0) {
        console.log(
          colorize(
            `  Extra ${result.extra.length} keys (not in reference):`,
            "yellow",
          ),
        );
        result.extra.slice(0, 10).forEach((keyPath) => {
          console.log(`    - ${keyPath.join(".")}`);
        });
        if (result.extra.length > 10) {
          console.log(
            colorize(`    ... and ${result.extra.length - 10} more`, "yellow"),
          );
        }
      }

      // Every one of them: each is a text the app shows wrong.
      if (result.placeholders.length > 0) {
        console.log(
          colorize(
            `  ${result.placeholders.length} texts change the placeholders:`,
            "yellow",
          ),
        );
        for (const { key, missing, extra } of result.placeholders) {
          const parts = [
            missing.length > 0 ? `missing ${missing.join(" ")}` : "",
            extra.length > 0 ? `not in English ${extra.join(" ")}` : "",
          ].filter(Boolean);
          console.log(`    - ${key}: ${parts.join("; ")}`);
        }
      }

      if (result.retired.length > 0) {
        console.log(
          colorize(
            `  ${result.retired.length} texts use a retired name:`,
            "yellow",
          ),
        );
        for (const { key, text } of result.retired) {
          console.log(`    - ${key}: ${text}`);
        }
      }

      console.log("");
    }
  }

  console.log("─".repeat(60));

  // Summary
  const validCount = Object.values(results).filter((r) => r.valid).length;
  const totalCount = LANGUAGES.length;

  if (hasErrors) {
    console.log(
      colorize(
        `\n✗ Validation failed: ${validCount}/${totalCount} languages passed`,
        "red",
      ),
    );
    process.exit(1);
  } else {
    console.log(
      colorize(
        `\n✓ All ${totalCount} languages have complete translations!`,
        "green",
      ),
    );
    process.exit(0);
  }
}

// Run validation
if (import.meta.main) validateTranslations();
