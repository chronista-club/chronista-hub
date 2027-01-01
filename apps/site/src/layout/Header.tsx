// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { CreoIcon } from '@chronista-club/creo-ui-icons'
import { BRAND } from '@chronista-club/creo-ui-icons/registry/brand'
import { createEffect, createMemo, createSignal, For, onCleanup, Show } from 'solid-js'
import { hubPortal } from '../content/hub'
import { PORTAL_ROUTES } from '../lib/routes'
import { splitTheme, THEME_FAMILIES, type ThemeFamilyId, type ThemeMode } from '../lib/theme'
import { usePortal } from '../state/portal-store'
import { A } from '../ui/RouterLink'

export default function Header() {
  const { locale, setLocale, t, theme, setTheme } = usePortal()
  const [themeOpen, setThemeOpen] = createSignal(false)
  let pickerRef: HTMLDivElement | undefined

  const parsedTheme = createMemo(() => splitTheme(theme()))
  const activeFamily = createMemo(
    () => THEME_FAMILIES.find((f) => f.id === parsedTheme().family) ?? THEME_FAMILIES[0],
  )

  createEffect(
    () => themeOpen(),
    (open) => {
      if (!open || typeof document === 'undefined') return
      const onPointerDown = (e: PointerEvent) => {
        if (pickerRef && !pickerRef.contains(e.target as Node)) {
          setThemeOpen(false)
        }
      }
      const onKeyDown = (e: KeyboardEvent) => {
        if (e.key === 'Escape') setThemeOpen(false)
      }
      document.addEventListener('pointerdown', onPointerDown)
      document.addEventListener('keydown', onKeyDown)
      onCleanup(() => {
        document.removeEventListener('pointerdown', onPointerDown)
        document.removeEventListener('keydown', onKeyDown)
      })
    },
  )

  const selectFamily = (family: ThemeFamilyId) => {
    setTheme(`${family}-${parsedTheme().mode}`)
  }

  const selectMode = (mode: ThemeMode) => {
    setTheme(`${parsedTheme().family}-${mode}`)
  }

  return (
    <header class="creo-header portal-header" data-variant="app">
      <div class="portal-header-inner">
        <A href="/" class="portal-brand">
          <img
            src="/favicon-64.png"
            alt={hubPortal.appName}
            width="28"
            height="28"
            class="portal-brand-icon"
          />
          <span class="portal-brand-title">{hubPortal.appName}</span>
          <span class="portal-brand-pill">{hubPortal.conceptName}</span>
        </A>

        <nav class="portal-nav" aria-label="Primary">
          <For each={PORTAL_ROUTES}>
            {(route) => (
              <A href={route.path} class="portal-nav-link">
                {t(route.navLabel)}
              </A>
            )}
          </For>
        </nav>

        <div class="portal-actions">
          <a
            href={hubPortal.webLobbyUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-icon-link"
            title="hub.chronista.club"
          >
            <span>{locale() === 'ja' ? 'Web ロビー ↗' : 'Web Lobby ↗'}</span>
          </a>

          <div class="portal-locale-switch" role="group" aria-label="Language">
            <button
              type="button"
              class="portal-locale-btn"
              data-active={locale() === 'ja' ? 'true' : undefined}
              onClick={() => setLocale('ja')}
            >
              JA
            </button>
            <button
              type="button"
              class="portal-locale-btn"
              data-active={locale() === 'en' ? 'true' : undefined}
              onClick={() => setLocale('en')}
            >
              EN
            </button>
          </div>

          <div class="portal-theme-picker" ref={pickerRef}>
            <button
              type="button"
              class="portal-theme-btn"
              aria-label="Switch theme"
              aria-haspopup="dialog"
              aria-expanded={themeOpen() ? 'true' : 'false'}
              onClick={() => setThemeOpen((prev) => !prev)}
            >
              <span class="portal-theme-dots" aria-hidden="true">
                <span style={{ background: activeFamily().dots[0] }} />
                <span style={{ background: activeFamily().dots[1] }} />
              </span>
              <span aria-hidden="true">{parsedTheme().mode === 'dark' ? '☾' : '☀'}</span>
            </button>

            <Show when={themeOpen()}>
              <div class="portal-theme-popover" role="dialog" aria-label="Theme">
                <div class="portal-theme-modes">
                  <button
                    type="button"
                    class="portal-mode-option"
                    data-active={parsedTheme().mode === 'dark' ? 'true' : undefined}
                    onClick={() => selectMode('dark')}
                  >
                    ☾ Dark
                  </button>
                  <button
                    type="button"
                    class="portal-mode-option"
                    data-active={parsedTheme().mode === 'light' ? 'true' : undefined}
                    onClick={() => selectMode('light')}
                  >
                    ☀ Light
                  </button>
                </div>
                <div class="portal-theme-families">
                  <For each={THEME_FAMILIES}>
                    {(fam) => (
                      <button
                        type="button"
                        class="portal-family-option"
                        data-active={parsedTheme().family === fam.id ? 'true' : undefined}
                        onClick={() => selectFamily(fam.id)}
                      >
                        <span
                          class="portal-family-swatch"
                          style={{ background: fam.dots[0] }}
                          aria-hidden="true"
                        />
                        <span>{fam.label}</span>
                      </button>
                    )}
                  </For>
                </div>
              </div>
            </Show>
          </div>

          <a
            href={hubPortal.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-icon-link"
            aria-label="GitHub Repository"
            title="GitHub"
          >
            <CreoIcon name={BRAND.github} size={17} />
          </a>
        </div>
      </div>
    </header>
  )
}
