// Interface texts. Every file in locales/ is a language; en.json is the template
// and the fallback. See docs/TRANSLATING.md.
const files = import.meta.glob("./locales/*.json", { eager: true, import: "default" });

export const LANGUAGES = Object.fromEntries(
  Object.entries(files).map(([path, texts]) => [path.slice("./locales/".length, -5), texts]),
);

const current = $state({ language: "en" });

/** The chosen language, else the system's, else English. */
export function setLanguage(choice, system) {
  const wanted = [choice, system, system?.split(/[-_]/)[0], "en"];
  current.language = wanted.find((code) => code && code in LANGUAGES);
  document.documentElement.lang = current.language;
}

export function t(key, values = {}) {
  const text = LANGUAGES[current.language][key] ?? LANGUAGES.en[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (match, name) => values[name] ?? match);
}

/** Errors from the application core arrive as `error.name|detail`. */
export function errorText(message) {
  const [key, ...rest] = String(message).split("|");
  return key in LANGUAGES.en ? t(key, { arg: rest.join("|") }) : String(message);
}
