// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { describe, expect, test } from 'bun:test'
import {
  APP_STORE_URL,
  hubPortal,
  MAC_DMG_URL,
  resolveDownloads,
  WEB_LOBBY_URL,
} from '../src/content/hub'
import { resolveEditorLinkOptions } from '../src/lib/editorLink'
import { pickText, resolveInitialLocale } from '../src/lib/i18n'
import { normalizePortalPath, pageTitleForPath, PORTAL_ROUTES } from '../src/lib/routes'
import { DEFAULT_THEME, isValidTheme, resolveTheme, THEME_STORAGE_KEY } from '../src/lib/theme'

describe('Chronista Hub portal content & App Store review invariants', () => {
  test('uses Chronista Hub as display app name and hub.anycreative.tech as canonical portal domain', () => {
    expect(hubPortal.appName).toBe('Chronista Hub')
    expect(hubPortal.conceptName).toBe('Hub')
    expect(hubPortal.domain).toBe('hub.anycreative.tech')
    expect(hubPortal.publisher).toBe('ANYCREATIVE, K.K.')
    expect(hubPortal.webLobbyUrl).toBe('https://hub.chronista.club')
  })

  test('covers all 3 core pillars, lobby surfaces, and connected Chronista ecosystem apps', () => {
    expect(hubPortal.pillars).toHaveLength(3)
    const surfaceIds = hubPortal.surfaces.map((s) => s.id)
    expect(surfaceIds).toEqual(
      expect.arrayContaining([
        'people',
        'machines',
        'channels',
        'organizations',
        'front-door',
        'apple-lobby',
        'desktop-lobby',
        'web-lobby',
      ]),
    )
    const ecoIds = hubPortal.ecosystemApps.map((a) => a.id)
    expect(ecoIds).toEqual(
      expect.arrayContaining(['vantage-point', 'creo-memories', 'lnx', 'chronista-club']),
    )
  })

  test('documents Creo ID PKCE auth, @handle/presence visibility, zero device sensor permissions, processors/retention, and account deletion in JA and EN', () => {
    expect(hubPortal.privacy.permissions.length).toBeGreaterThanOrEqual(6)
    const joinedJa = hubPortal.privacy.permissions
      .map((p) => `${p.title.ja} ${p.purpose.ja} ${p.detail.ja}`)
      .join(' ')
    const joinedEn = hubPortal.privacy.permissions
      .map((p) => `${p.title.en} ${p.purpose.en} ${p.detail.en}`)
      .join(' ')

    expect(joinedJa).toContain('Creo ID')
    expect(joinedJa).toContain('PKCE')
    expect(joinedJa).toContain('@handle')
    expect(joinedJa).toContain('カメラ')
    expect(joinedJa).toContain('要求しません')
    expect(joinedJa).toContain('Auth0')
    expect(joinedJa).toContain('Cloudflare')
    expect(joinedJa).toContain('保持期間')
    expect(joinedJa).toContain('端末ごとの未読カーソル')
    expect(joinedJa).toContain('アカウント削除')
    expect(joinedJa).toContain('iOS / visionOS')
    expect(joinedJa).toContain('Follow')
    expect(joinedJa).toContain('招待')
    expect(joinedJa).toContain('参加情報')
    expect(joinedJa).toContain('hub.chronista.club/settings')
    expect(joinedJa).toContain('自動継承')
    expect(joinedJa).not.toContain('順次整備中')
    expect(joinedJa).toContain('削除')

    const deletionPerm = hubPortal.privacy.permissions[hubPortal.privacy.permissions.length - 1]
    expect(deletionPerm.detail.ja).not.toContain('`')
    expect(deletionPerm.detail.en).not.toContain('`')
    expect(deletionPerm.detail.ja).toContain('iOS / visionOS')
    expect(deletionPerm.detail.en).toContain('iOS / visionOS')

    expect(joinedEn).toContain('Creo ID')
    expect(joinedEn).toContain('PKCE')
    expect(joinedEn).toContain('@handle')
    expect(joinedEn).toContain('zero permissions')
    expect(joinedEn).toContain('Auth0')
    expect(joinedEn).toContain('Cloudflare')
    expect(joinedEn).toContain('Retention')
    expect(joinedEn).toContain('per-device read cursors')
    expect(joinedEn).not.toContain('read cursors across your devices')
    expect(joinedEn).toContain('iOS / visionOS')
    expect(joinedEn).toContain('Follows, invites, memberships')
    expect(joinedEn).toContain('hub.chronista.club/settings')
    expect(joinedEn).toContain('automatically promote')
    expect(joinedEn).not.toContain('currently in preparation')
    expect(joinedEn).toContain('deletion')
  })
})

describe('3-way CTA single-constant switching (Web Lobby + App Store + Mac DMG)', () => {
  test('Web Lobby is immediately active while App Store and Mac DMG default to Coming Soon', () => {
    expect(WEB_LOBBY_URL).toBe('https://hub.chronista.club')
    expect(APP_STORE_URL).toBeNull()
    expect(MAC_DMG_URL).toBeNull()

    const actions = resolveDownloads()
    expect(actions).toHaveLength(3)

    const web = actions.find((a) => a.id === 'web-lobby')
    const store = actions.find((a) => a.id === 'app-store')
    const mac = actions.find((a) => a.id === 'mac-dmg')

    expect(web?.available).toBe(true)
    expect(web?.primary).toBe(true)
    expect(web?.href).toBe('https://hub.chronista.club')

    expect(store?.available).toBe(false)
    expect(store?.href).toBeNull()
    expect(store?.badge?.en).toBe('Coming Soon')

    expect(mac?.available).toBe(false)
    expect(mac?.href).toBeNull()
    expect(mac?.badge?.en).toBe('Coming Soon')
  })

  test('setting App Store or Mac DMG constants activates those CTAs without touching UI components', () => {
    const storeUrl = 'https://apps.apple.com/jp/app/chronista-hub/id0000000000'
    const macUrl = 'https://github.com/chronista-club/chronista-hub/releases/latest'
    const actions = resolveDownloads({ appStoreUrl: storeUrl, macDmgUrl: macUrl })

    const store = actions.find((a) => a.id === 'app-store')
    const mac = actions.find((a) => a.id === 'mac-dmg')

    expect(store?.available).toBe(true)
    expect(store?.href).toBe(storeUrl)
    expect(store?.badge).toBeUndefined()

    expect(mac?.available).toBe(true)
    expect(mac?.href).toBe(macUrl)
    expect(mac?.badge).toBeUndefined()
  })
})

describe('4-route portal routing, oldschool-dark default theme, locale, and DEV editor link guard', () => {
  test('normalizes the 5 canonical portal routes and rejects unknown routes', () => {
    expect(PORTAL_ROUTES.map((r) => r.path)).toEqual(['/', '/guide', '/terms', '/privacy', '/support'])
    expect(normalizePortalPath('')).toBe('/')
    expect(normalizePortalPath('/')).toBe('/')
    expect(normalizePortalPath('/guide/')).toBe('/guide')
    expect(normalizePortalPath('/terms')).toBe('/terms')
    expect(normalizePortalPath('/privacy')).toBe('/privacy')
    expect(normalizePortalPath('/support/')).toBe('/support')
    expect(normalizePortalPath('/unknown')).toBeNull()

    expect(pageTitleForPath('/terms', 'en')).toContain('Terms')
    expect(pageTitleForPath('/terms', 'ja')).toContain('利用規約')
    expect(pageTitleForPath('/privacy', 'en')).toContain('Privacy')
    expect(pageTitleForPath('/guide', 'ja')).toContain('Chronista Hub')
  })

  test('documents zero-tolerance UGC terms, report/block/filtering, and 24-hour enforcement in JA and EN without raw markdown', () => {
    expect(hubPortal.terms.version).toBe('1.0')
    expect(hubPortal.terms.articles.length).toBeGreaterThanOrEqual(4)
    const ja = [
      hubPortal.terms.summary.ja,
      hubPortal.terms.contactNote.ja,
      ...hubPortal.terms.articles.flatMap((a) => [
        a.title.ja,
        a.body.ja,
        ...(a.bullets?.map((b) => b.ja) ?? []),
      ]),
    ].join(' ')
    const en = [
      hubPortal.terms.summary.en,
      hubPortal.terms.contactNote.en,
      ...hubPortal.terms.articles.flatMap((a) => [
        a.title.en,
        a.body.en,
        ...(a.bullets?.map((b) => b.en) ?? []),
      ]),
    ].join(' ')
    expect(ja).toContain('ゼロトレランス')
    expect(ja).toContain('24 時間以内')
    expect(ja).toContain('通報')
    expect(ja).toContain('ブロック')
    expect(ja).toContain('フィルタ')
    expect(ja).not.toContain('`')
    expect(ja).not.toContain('**')
    expect(en.toLowerCase()).toContain('zero tolerance')
    expect(en).toContain('24 hours')
    expect(en.toLowerCase()).toContain('report')
    expect(en.toLowerCase()).toContain('block')
    expect(en.toLowerCase()).toContain('filter')
    expect(en).not.toContain('`')
    expect(en).not.toContain('**')
  })

  test('defaults theme to oldschool-dark (distinct from lnx sora-dark) and validates Creo UI 12-theme identifiers', () => {
    expect(DEFAULT_THEME).toBe('oldschool-dark')
    expect(THEME_STORAGE_KEY).toBe('hub-portal.theme')
    expect(isValidTheme('oldschool-dark')).toBe(true)
    expect(isValidTheme('sora-dark')).toBe(true)
    expect(isValidTheme('tale-light')).toBe(true)
    expect(isValidTheme('neon-purple')).toBe(false)
    expect(resolveTheme(null)).toBe('oldschool-dark')
    expect(resolveTheme('invalid')).toBe('oldschool-dark')
    expect(resolveTheme('mint-dark')).toBe('mint-dark')
  })

  test('resolves JA/EN locale from storage or browser language', () => {
    expect(resolveInitialLocale('en', 'ja-JP')).toBe('en')
    expect(resolveInitialLocale(null, 'en-US')).toBe('en')
    expect(resolveInitialLocale(null, 'ja-JP')).toBe('ja')
    expect(resolveInitialLocale('invalid', undefined)).toBe('ja')
    expect(pickText({ ja: '日本語', en: 'English' }, 'en')).toBe('English')
  })

  test('enables Editor Link only in DEV and never in production builds', () => {
    expect(resolveEditorLinkOptions(false, 'https:', 'hub.anycreative.tech')).toBeUndefined()
    expect(resolveEditorLinkOptions(true, 'http:', 'localhost:13620')).toEqual({
      app: 'hub-portal',
    })
    expect(resolveEditorLinkOptions(true, 'https:', 'localhost:13620')).toEqual({
      app: 'hub-portal',
      url: 'wss://localhost:13620/_creo/link',
    })
  })
})
