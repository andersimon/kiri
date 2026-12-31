// The page's texts. kiri writes those of its language on the line below before serving this file.
const TEXTS = {};

/** A text of the page, with its %{name} pieces filled in. */
export function t(key, values = {}) {
  return (TEXTS[key] ?? key).replace(/%\{(\w+)\}/g, (all, name) => values[name] ?? all);
}
