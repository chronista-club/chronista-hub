// Action: mem_1Cia9FmTvcNxGrjezeosV9
import type { JSX } from '@solidjs/web'
import { createContext, createEffect, createSignal, useContext } from 'solid-js'
import type { Locale, LocalizedText } from '../content/schema'
import { LOCALE_STORAGE_KEY, pickText, resolveInitialLocale } from '../lib/i18n'
import {
  type CreoThemeId,
  DEFAULT_THEME,
  resolveTheme,
  THEME_STORAGE_KEY,
} from '../lib/theme'

interface PortalContextValue {
  locale: () => Locale
  setLocale: (next: Locale) => void
  t: (text: LocalizedText) => string
  theme: () => CreoThemeId
  setTheme: (next: CreoThemeId) => void
}

const PortalContext = createContext<PortalContextValue | null>(null)

function readInitialLocale(): Locale {
  if (typeof window === 'undefined') return 'ja'
  try {
    const stored = window.localStorage.getItem(LOCALE_STORAGE_KEY)
    return resolveInitialLocale(stored, window.navigator?.language)
  } catch {
    return 'ja'
  }
}

function readInitialTheme(): CreoThemeId {
  if (typeof window === 'undefined') return DEFAULT_THEME
  try {
    return resolveTheme(window.localStorage.getItem(THEME_STORAGE_KEY))
  } catch {
    return DEFAULT_THEME
  }
}

export function PortalProvider(props: { children?: JSX.Element }) {
  const [locale, setLocaleSignal] = createSignal<Locale>(readInitialLocale())
  const [theme, setThemeSignal] = createSignal<CreoThemeId>(readInitialTheme())

  createEffect(
    () => locale(),
    (current) => {
      if (typeof document !== 'undefined') {
        document.documentElement.lang = current
      }
      if (typeof window !== 'undefined') {
        try {
          window.localStorage.setItem(LOCALE_STORAGE_KEY, current)
        } catch {}
      }
    },
  )

  createEffect(
    () => theme(),
    (current) => {
      if (typeof document !== 'undefined') {
        document.documentElement.setAttribute('data-theme', current)
      }
      if (typeof window !== 'undefined') {
        try {
          window.localStorage.setItem(THEME_STORAGE_KEY, current)
        } catch {}
      }
    },
  )

  const value: PortalContextValue = {
    locale,
    setLocale: (next) => setLocaleSignal(next),
    t: (text) => pickText(text, locale()),
    theme,
    setTheme: (next) => setThemeSignal(next),
  }

  return <PortalContext value={value}>{props.children}</PortalContext>
}

export function usePortal(): PortalContextValue {
  const ctx = useContext(PortalContext)
  if (!ctx) {
    throw new Error('usePortal must be used within PortalProvider')
  }
  return ctx
}
