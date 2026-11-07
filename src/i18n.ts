// Display language. Vietnamese source text is the message key; other locales map it to a translation.
import {en} from './i18n-en.ts';

export type Language = 'vi' | 'en';
export const languages: readonly Language[] = ['vi', 'en'];
export const languageNames: Record<Language, string> = {vi: 'Tiếng Việt', en: 'English'};
const catalogs: Record<Exclude<Language, 'vi'>, Readonly<Record<string, string>>> = {en};

export function parseLanguage(value: unknown): Language | undefined {
  if (typeof value !== 'string') return undefined;
  const code = value.trim().toLowerCase().slice(0, 2);
  return code === 'vi' || code === 'en' ? code : undefined;
}
/** --lang beats KAPYGIT_LANG; the saved setting is applied once the configuration is read. */
export function startupLanguage(argv: readonly string[] = process.argv, env: NodeJS.ProcessEnv = process.env): Language | undefined {
  const index = argv.indexOf('--lang');
  return parseLanguage(index >= 0 ? argv[index + 1] : undefined) || parseLanguage(env.KAPYGIT_LANG);
}

let active: Language = startupLanguage() || 'vi';
const listeners = new Set<(language: Language) => void>();
export function language(): Language { return active; }
export function setLanguage(next: Language) {
  if (next === active) return;
  active = next;
  for (const listener of listeners) listener(next);
}
export function onLanguageChange(listener: (language: Language) => void): () => void { listeners.add(listener); return () => listeners.delete(listener); }

/** Joins template parts into the catalog key: `Đã thêm ${x}` → "Đã thêm {0}". */
export function messageKey(parts: readonly string[]): string {
  return parts.reduce((key, part, index) => index ? `${key}{${index - 1}}${part}` : part, '');
}
function fill(template: string, values: readonly unknown[]): string {
  return template.replace(/\{(\d+)\}/g, (match, index: string) => Number(index) < values.length ? String(values[Number(index)]) : match);
}
export function translate(key: string, target: Language = active): string | undefined {
  return target === 'vi' ? key : catalogs[target][key];
}
/**
 * t('Vietnamese text') or t`Vietnamese ${value} text`. Untranslated keys fall back to Vietnamese,
 * and test/i18n.test.ts fails when a key in src/ has no English entry.
 */
export function t(source: string | TemplateStringsArray, ...values: unknown[]): string {
  if (typeof source === 'string') return active === 'vi' ? source : catalogs[active][source] ?? source;
  const key = messageKey(source), translated = active === 'vi' ? undefined : catalogs[active][key];
  return translated === undefined ? source.reduce((text, part, index) => index ? text + String(values[index - 1]) + part : part, '') : fill(translated, values);
}
