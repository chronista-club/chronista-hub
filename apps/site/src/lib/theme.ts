// Action: mem_1Cia9FmTvcNxGrjezeosV9

export const THEME_FAMILIES = [
  { id: 'oldschool', label: 'Old School', dots: ['#f59e0b', '#1c1917'] },
  { id: 'mint', label: 'Creo', dots: ['#34d399', '#0f1f1c'] },
  { id: 'sora', label: 'Sora', dots: ['#38bdf8', '#0f172a'] },
  { id: 'tale', label: 'Tale', dots: ['#a78bfa', '#181526'] },
  { id: 'contrast', label: 'Contrast', dots: ['#f8fafc', '#09090b'] },
  { id: 'ichimi', label: 'Ichimi', dots: ['#f87171', '#1f1315'] },
] as const

export type ThemeFamilyId = (typeof THEME_FAMILIES)[number]['id']
export type ThemeMode = 'dark' | 'light'
export type CreoThemeId = `${ThemeFamilyId}-${ThemeMode}`

export const DEFAULT_THEME: CreoThemeId = 'oldschool-dark'
export const THEME_STORAGE_KEY = 'hub-portal.theme'

const THEME_PATTERN = /^(mint|sora|contrast|oldschool|tale|ichimi)-(light|dark)$/

export function isValidTheme(value: unknown): value is CreoThemeId {
  return typeof value === 'string' && THEME_PATTERN.test(value)
}

export function resolveTheme(stored: string | null | undefined): CreoThemeId {
  return isValidTheme(stored) ? stored : DEFAULT_THEME
}

export function splitTheme(theme: CreoThemeId): { family: ThemeFamilyId; mode: ThemeMode } {
  const [family, mode] = theme.split('-') as [ThemeFamilyId, ThemeMode]
  return { family, mode }
}
