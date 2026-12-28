import portuguese from "./pt-BR.json";

export type Language = "system" | "pt-BR" | "en";
const key = "basis.language";
export function preferredLanguage(): Language {
  try {
    const saved = localStorage.getItem(key);
    if (saved === "pt-BR" || saved === "en") return saved;
  } catch {
    /* Storage can be unavailable in a restricted webview. */
  }
  return "system";
}
export function resolveLanguage(choice: Language, system: string) {
  return choice === "system"
    ? /^pt(?:-|$)/i.test(system)
      ? "pt-BR"
      : "en"
    : choice;
}
export const locale = resolveLanguage(preferredLanguage(), navigator.language);
export function chooseLanguage(choice: Language) {
  localStorage.setItem(key, choice);
  location.reload();
}
export function tr(message: string, language: string = locale): string {
  return language === "pt-BR" && Object.hasOwn(portuguese, message)
    ? portuguese[message as keyof typeof portuguese]
    : message;
}
export function viewTitle(view: { id: string; name: string }) {
  return view.id.startsWith("builtin:") ? tr(view.name) : view.name;
}

export function message(pattern: string, ...values: (string | number)[]) {
  return tr(pattern).replace(/\{(\d+)\}/g, (_, index: string) =>
    String(values[Number(index)] ?? ""),
  );
}
