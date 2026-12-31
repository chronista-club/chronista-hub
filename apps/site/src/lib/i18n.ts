// Action: mem_1Cia9FmTvcNxGrjezeosV9
import type { Locale, LocalizedText } from '../content/schema'

export const LOCALE_STORAGE_KEY = 'hub-portal.locale'

export function isLocale(value: unknown): value is Locale {
  return value === 'ja' || value === 'en'
}

export function resolveInitialLocale(
  stored: string | null | undefined,
  browserLanguage?: string | null,
): Locale {
  if (isLocale(stored)) return stored
  if (browserLanguage && browserLanguage.toLowerCase().startsWith('en')) {
    return 'en'
  }
  return 'ja'
}

export function pickText(text: LocalizedText, locale: Locale): string {
  return text[locale]
}
