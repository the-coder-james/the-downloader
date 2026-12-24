// Japanese text, keyed by the English text in the code. Machine-checked for
// completeness (index.ts), but written by a non-native speaker: have a native
// speaker review it before a release (see docs/06-development.md).
import { shell } from "./ja/shell";
import { download } from "./ja/download";
import { browser } from "./ja/browser";
import { settings } from "./ja/settings";

export const ja = {
  ...shell,
  ...download,
  ...browser,
  ...settings,
};
