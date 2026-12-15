import i18next from "eslint-plugin-i18next";
import tsParser from "@typescript-eslint/parser";
import danywhere from "./scripts/eslint/element-comparisons.js";

export default [
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: {
      parser: tsParser,
      parserOptions: {
        ecmaFeatures: {
          jsx: true,
        },
      },
    },
    plugins: {
      i18next,
    },
    rules: {
      // Catch text in JSX that should be translated
      "i18next/no-literal-string": [
        "error",
        {
          markupOnly: true, // Only check JSX content, not all strings
          ignoreAttribute: [
            "className",
            "style",
            "type",
            "id",
            "name",
            "key",
            "data-*",
            "aria-*",
          ], // Ignore common non-translatable attributes
        },
      ],
    },
  },
  {
    // Component tests: an element in `expect` goes through src/test/same.ts,
    // since a failing matcher would print the whole window. The rule asks
    // the types, so these files are linted with the project's tsconfig.
    files: ["src/**/*.test.tsx"],
    languageOptions: {
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: { danywhere },
    rules: {
      "danywhere/element-comparisons": "error",
    },
  },
];
