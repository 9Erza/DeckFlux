# Translating DeckFlux

All interface texts are in [`app/src/locales`](../app/src/locales), one JSON file per language.
`en.json` is the template and the fallback.

To add a language:

1. Copy `en.json` to `<code>.json`, using the language code (`de`, `fr`, `pt-BR`).
2. Set `_name` to the language's own name and translate the values. Keep the keys and the
   `{placeholders}`.
3. Run `cargo test --workspace`. It fails if a key is missing or unknown.

No code changes are needed. The app uses the language chosen in its settings, else the system
language, else English.

New interface text must go into the locale files (`en.json` and `pl.json`), never into the code.
