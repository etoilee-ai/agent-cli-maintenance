export const locales = ['en', 'zh-CN'] as const;
export type Locale = (typeof locales)[number];

export function translate(locale: Locale) {
  return (english: string, chinese: string) => (locale === 'zh-CN' ? chinese : english);
}

// The checker runs in a single document. Node tests default to English.
export const pageLocale =
  typeof document !== 'undefined' && document.documentElement.lang === 'zh-CN' ? 'zh-CN' : 'en';
export const t = translate(pageLocale);
