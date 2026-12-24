# ADR-0017: Interface languages (English and Japanese)

- Status: accepted (2026-12-24). English and Japanese are built. The Japanese text was written without a native speaker and needs a native review before a release. Right-to-left layout waits until a right-to-left language is added.

## Context

The interface was English only. The first languages are English and Japanese (decision 2026-12-24). The interface has about 450 strings in React, some text drawn by the Rust side (the dangerous-site warning page, the "Download this video" button on web pages), error messages and advice from Rust, and the browser extension. The app is small, and a translation library would add more than it saves.

## Decision

- **English text is the key.** Code reads `t("Find video")`, so it stays readable and an English build needs no dictionary. Japanese lives in `src/i18n/ja/*.ts`, one file per area, joined in `src/i18n/ja.ts`.
- **Completeness is checked by the compiler.** `t()` only accepts keys that `ja.ts` has, so a new English string fails `tsc` until it has a Japanese text. `npm run test:i18n` checks that placeholders match, that no key is unused, and that no key has two different texts.
- **Placeholders and markup:**
  - `{name}` placeholders are filled by `t(key, vars)`; numbers are formatted for the language (1,234).
  - `plural(n, one, other)` picks the English singular; Japanese has one form.
  - Text with elements inside (a link or bold text mid-sentence) uses `tx()`, so each language can put the element where its word order needs it.
- **Messages from Rust stay English there, and are translated in the UI.** Errors, yt-dlp advice (`errors.rs`), job stages, tool descriptions and the scriptlets status keep one language in logs and diagnostics, which support needs. `tr()` (`src/i18n/backend.ts`) translates them for display, paragraph by paragraph:
  - exact messages are looked up;
  - messages with a varying part ("Could not start yt-dlp: …") match a pattern and keep the detail;
  - unknown text is shown as it came.

  `npm run test:i18n` fails if a translated message no longer exists in the Rust source, so rewording one there is noticed.
- **Choosing the language:**
  - The setting is "Same as the system", English or Japanese (`Settings.language`, default `system`).
  - The UI resolves "system" from the OS's preferred languages (`navigator.languages`): Japanese if a Japanese entry comes before any English one.
  - It sets `<html lang>`, so screen readers, fonts and line breaking follow, and redraws the interface.
- **Text the Rust side draws:** the UI tells Rust the resolved language (`set_ui_language`). The warning page and its tab title use it. The page script gets it when the tab is created and again from `page_config` on each page load, for the "Download this video" button.
- **Dates, numbers and language names** use `Intl` with the chosen language: `toLocaleString`, `Intl.DisplayNames`, `Intl.ListFormat`. Relative times ("3 min ago" / "3 分前") come from the dictionary.
- **Japanese typography:** Japanese system fonts come after the Latin ones, because Windows' Segoe UI has no Japanese glyphs. Body text uses `line-break: strict` and `word-break: auto-phrase` where supported.
- **The browser extension** uses the browser's own mechanism, `_locales/en` and `_locales/ja`. It follows the browser's language, not the app's setting, because it runs in the browser.

## Consequences

- ➕ No new dependency. Missing translations are build errors, not blank or English text found later.
- ➕ Logs, diagnostics and crash reports stay in one language.
- ➖ Rewording an English string means changing the key in the code and in `ja/*.ts` (the compiler points to both).
- ➖ A Rust message without an entry in `backend.ts` shows in English in the Japanese interface. Common messages are listed; the test only checks that listed ones still exist.
- ➖ The native date-and-time picker follows the OS language, not the app setting.
- ➖ The Japanese text needs a native speaker's review. Until then, treat it as a draft.
