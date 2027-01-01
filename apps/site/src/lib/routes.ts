// Action: mem_1Cia9FmTvcNxGrjezeosV9
import type { Locale, LocalizedText } from '../content/schema'

export type PortalRoutePath = '/' | '/guide' | '/terms' | '/privacy' | '/support'

export interface PortalRouteMeta {
  path: PortalRoutePath
  navLabel: LocalizedText
  pageTitle: LocalizedText
}

export const PORTAL_ROUTES: readonly PortalRouteMeta[] = [
  {
    path: '/',
    navLabel: { ja: '概要', en: 'Overview' },
    pageTitle: {
      ja: 'Chronista Hub — 人とマシンと場の、息遣いのインデックス',
      en: 'Chronista Hub — People, Machines, Channels & Public Front Door',
    },
  },
  {
    path: '/guide',
    navLabel: { ja: '使い方', en: 'Guide' },
    pageTitle: {
      ja: '使い方ガイド — Chronista Hub',
      en: 'Quick Start & Guide — Chronista Hub',
    },
  },
  {
    path: '/terms',
    navLabel: { ja: '利用規約', en: 'Terms' },
    pageTitle: {
      ja: '利用規約 — Chronista Hub',
      en: 'Terms of Use — Chronista Hub',
    },
  },
  {
    path: '/privacy',
    navLabel: { ja: 'プライバシー', en: 'Privacy' },
    pageTitle: {
      ja: 'プライバシーポリシー — Chronista Hub',
      en: 'Privacy Policy — Chronista Hub',
    },
  },
  {
    path: '/support',
    navLabel: { ja: 'サポート', en: 'Support' },
    pageTitle: {
      ja: 'サポート & FAQ — Chronista Hub',
      en: 'Support & FAQ — Chronista Hub',
    },
  },
] as const

export function normalizePortalPath(pathname: string): PortalRoutePath | null {
  const trimmed = pathname.trim()
  if (trimmed === '' || trimmed === '/') return '/'
  const withoutTrailing = trimmed.endsWith('/') ? trimmed.slice(0, -1) : trimmed
  const hit = PORTAL_ROUTES.find((r) => r.path === withoutTrailing)
  return hit ? hit.path : null
}

export function pageTitleForPath(pathname: string, locale: Locale): string {
  const normalized = normalizePortalPath(pathname)
  const hit = PORTAL_ROUTES.find((r) => r.path === normalized) ?? PORTAL_ROUTES[0]
  return hit.pageTitle[locale]
}
