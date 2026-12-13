// ESLint flat config for the frontend (src/main.js + src/lib/*).
// Scope is deliberately minimal for the legacy single-file codebase:
// catch undefined variables (typos across the 100+ element lookups) and
// surface unused bindings, without style rules that would churn the
// whole file. Tighten as the module split continues.
import globals from 'globals';

export default [
  {
    files: ['src/**/*.js'],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: 'module',
      globals: {
        ...globals.browser,
      },
    },
    rules: {
      'no-undef': 'error',
      'no-unused-vars': [
        'warn',
        {
          argsIgnorePattern: '^_',
          varsIgnorePattern: '^_',
          // `catch (e) {}` best-effort sites are deliberate; don't warn
          // on their (unused) error bindings.
          caughtErrors: 'none',
        },
      ],
      // Intentional best-effort cleanups (event unlisten, probe fallback)
      // keep commented empty catches; anything else must report.
      'no-empty': ['warn', { allowEmptyCatch: true }],
    },
  },
  {
    // Tests run under Node, not the browser.
    files: ['src/lib/*.test.js'],
    languageOptions: {
      globals: {
        ...globals.node,
      },
    },
  },
  {
    ignores: ['dist/**', 'node_modules/**'],
  },
];
