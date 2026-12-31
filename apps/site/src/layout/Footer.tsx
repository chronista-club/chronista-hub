// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { For } from 'solid-js'
import { hubPortal } from '../content/hub'
import { PORTAL_ROUTES } from '../lib/routes'
import { usePortal } from '../state/portal-store'
import { A } from '../ui/RouterLink'

export default function Footer() {
  const { t, locale } = usePortal()

  return (
    <footer class="portal-footer">
      <div class="portal-footer-inner">
        <div class="portal-footer-brand">
          <div class="portal-footer-title-row">
            <img src="/favicon-64.png" alt="" width="20" height="20" class="portal-brand-icon" />
            <strong>{hubPortal.appName}</strong>
            <span class="portal-footer-sub">({hubPortal.domain})</span>
          </div>
          <p class="portal-footer-copy">
            {locale() === 'ja'
              ? '人とマシンと場の、息遣いのインデックス。Powered by club-unison & Creo UI。'
              : 'A living index of people, machines, and shared channels. Powered by club-unison & Creo UI.'}
          </p>
        </div>

        <nav class="portal-footer-links" aria-label="Footer">
          <For each={PORTAL_ROUTES}>
            {(route) => (
              <A href={route.path} class="portal-footer-link">
                {t(route.navLabel)}
              </A>
            )}
          </For>
          <a
            href={hubPortal.webLobbyUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-footer-link"
          >
            Web Lobby
          </a>
          <a
            href={hubPortal.corporateUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-footer-link"
          >
            ANYCREATIVE
          </a>
          <a
            href={hubPortal.repoUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-footer-link"
          >
            GitHub
          </a>
        </nav>
      </div>

      <div class="portal-footer-legal">
        <span>
          © {new Date().getFullYear()} {hubPortal.publisher}
        </span>
        <span>{hubPortal.hero.motto}</span>
      </div>
    </footer>
  )
}
