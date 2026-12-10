# Google Translate

Translate typed text, the current selection, or your newest copied text with Google Translate.

## Features

- Works immediately without an account (`gt <text>` or invoke on a selection/clipboard entry).
- Optional second language automatically swaps when input is already in your target language.
- Optional Google Cloud API key fallback when the free route is rate-limited, using the Neural Machine Translation (v2) model (`format: "text"`) with monthly character usage tracking.
- Enter pastes the translation (or copies first when the source selection is not editable); **⌘↵** / **Ctrl+Enter** performs the alternate action.
- **⌘K** offers **Show Full Translation**, **Translate into…**, and **Open in Google Translate**.

## Privacy

Typed text, selected text, or clipboard input (along with target language codes) is sent to `translate.google.com` or, when using your own API key, to `translation.googleapis.com` with your key in the `X-goog-api-key` header only. Flash keeps no account, no translation history, and logs no user text, results, language pairs, or API keys. Only numeric usage counts and free-route cooldown timestamps stay in plugin storage.
