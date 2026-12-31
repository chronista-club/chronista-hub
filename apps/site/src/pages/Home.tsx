// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { createMemo, For, Show } from 'solid-js'
import { hubPortal, resolveDownloads } from '../content/hub'
import { usePortal } from '../state/portal-store'
import { A } from '../ui/RouterLink'

export default function Home() {
  const { t, locale } = usePortal()
  const downloads = createMemo(() => resolveDownloads())

  return (
    <div class="portal-stack">
      {/* ── Hero Stage ── */}
      <section class="portal-hero">
        <div class="portal-hero-grid">
          <div class="portal-hero-copy">
            <div class="portal-eyebrow-row">
              <span class="creo-badge portal-badge-accent">{t(hubPortal.hero.eyebrow)}</span>
              <span class="portal-motto-pill">{hubPortal.hero.motto}</span>
            </div>

            <div class="portal-hero-identity">
              <img
                src="/icon-256.png"
                alt={hubPortal.appName}
                width="76"
                height="76"
                class="portal-hero-appicon"
              />
              <div>
                <h1 class="portal-hero-title">{hubPortal.appName}</h1>
                <p class="portal-hero-subtitle">{t(hubPortal.hero.tagline)}</p>
              </div>
            </div>

            <p class="portal-hero-lead">{t(hubPortal.hero.lead)}</p>

            <div class="portal-dl-grid">
              <For each={downloads()}>
                {(dl) => (
                  <Show
                    when={dl.available && dl.href}
                    fallback={
                      <div class="portal-dl-card portal-dl-disabled" aria-disabled="true">
                        <div class="portal-dl-top">
                          <span class="portal-dl-label">{t(dl.label)}</span>
                          <Show when={dl.badge}>
                            {(badge) => <span class="portal-coming-badge">{t(badge())}</span>}
                          </Show>
                        </div>
                        <span class="portal-dl-sub">{t(dl.sublabel)}</span>
                      </div>
                    }
                  >
                    <a
                      href={dl.href!}
                      target="_blank"
                      rel="noopener noreferrer"
                      class="portal-dl-card"
                      data-primary={dl.primary ? 'true' : undefined}
                    >
                      <div class="portal-dl-top">
                        <span class="portal-dl-label">{t(dl.label)}</span>
                        <span aria-hidden="true">↗</span>
                      </div>
                      <span class="portal-dl-sub">{t(dl.sublabel)}</span>
                    </a>
                  </Show>
                )}
              </For>
            </div>

            <p class="portal-platforms-note">{t(hubPortal.hero.platforms)}</p>
          </div>

          {/* ── Unison Topology Visual Card ── */}
          <aside class="creo-card portal-topology-card" aria-label="Chronista Hub Topology Overview">
            <div class="portal-topology-header">
              <span class="portal-mono-kicker">UNISON TOPOLOGY · hub.chronista.club</span>
              <span class="portal-status-dot">
                <span class="portal-live-indicator" aria-hidden="true" />
                QUIC + WebSocket Mux
              </span>
            </div>

            <div class="portal-topology-stage">
              <div class="portal-topo-column">
                <span class="portal-topo-heading">
                  {locale() === 'ja' ? '端末 & クライアント' : 'Surfaces & Nodes'}
                </span>
                <div class="portal-topo-node">Web (WSS / WebTransport)</div>
                <div class="portal-topo-node">iPhone · iPad · Vision Pro</div>
                <div class="portal-topo-node">macOS Menu Bar Desktop</div>
                <div class="portal-topo-node">Vantage Point · Rust SDK</div>
              </div>

              <div class="portal-topo-hub">
                <div class="portal-topo-hub-core">
                  <img src="/favicon-64.png" alt="" width="30" height="30" />
                  <strong>{hubPortal.conceptName}</strong>
                  <span>{'Node Tree\nPresence · Relay'}</span>
                </div>
              </div>

              <div class="portal-topo-column">
                <span class="portal-topo-heading">
                  {locale() === 'ja' ? 'つながる名義と場' : 'Identities & Spaces'}
                </span>
                <div class="portal-topo-node portal-topo-node-app">People (@handle)</div>
                <div class="portal-topo-node portal-topo-node-app">Machines (agent@machine)</div>
                <div class="portal-topo-node portal-topo-node-app">Channels (#slug) &amp; Orgs</div>
                <div class="portal-topo-node portal-topo-node-app">Front Door (/@handle)</div>
              </div>
            </div>

            <div class="portal-topology-footer">
              <span>Unison QUIC `:12879`</span>
              <span>Creo ID (OAuth2 PKCE)</span>
              <span>Lean 4 / Quint Verified</span>
            </div>
          </aside>
        </div>
      </section>

      {/* ── 3 Core Pillars ── */}
      <section class="portal-section">
        <div class="portal-section-head">
          <span class="portal-mono-kicker">ARCHITECTURE &amp; EXPERIENCE</span>
          <h2 class="portal-section-title">
            {locale() === 'ja'
              ? '公開範囲の納得感と、人・マシンの軽やかな同居をひとつに'
              : 'User-controlled presence and effortless human-machine collaboration'}
          </h2>
        </div>

        <div class="portal-pillars-grid">
          <For each={hubPortal.pillars}>
            {(pillar) => (
              <article class="creo-card portal-pillar-card">
                <span class="portal-mono-kicker">{pillar.eyebrow}</span>
                <h3 class="portal-card-title">{t(pillar.title)}</h3>
                <p class="portal-card-body">{t(pillar.body)}</p>
                <ul class="portal-bullet-list">
                  <For each={pillar.highlights}>{(item) => <li>{t(item)}</li>}</For>
                </ul>
              </article>
            )}
          </For>
        </div>
      </section>

      {/* ── Surfaces & Building Blocks Showcase ── */}
      <section class="portal-section">
        <div class="portal-section-head">
          <span class="portal-mono-kicker">SURFACES &amp; BUILDING BLOCKS</span>
          <h2 class="portal-section-title">
            {locale() === 'ja'
              ? '単一プロトコルで揃う 4 つのロビー要素と 3 つのクライアント面'
              : 'Unified lobby primitives across Web, Apple Spatial/Mobile, and Desktop'}
          </h2>
          <p class="portal-section-desc">
            {locale() === 'ja'
              ? 'すべてのクライアント面が同じ Unison チャネルと認可境界を共有するため、どの端末から開いても在席・未読位置・公開範囲が即座に揃います。'
              : 'Every client connects to the exact same Unison channels and authorization rules, keeping presence, read cursors, and visibility synchronized.'}
          </p>
        </div>

        <div class="portal-gear-grid">
          <For each={hubPortal.surfaces}>
            {(surface) => (
              <article class="creo-card portal-gear-card">
                <div class="portal-gear-top">
                  <span class="portal-gear-maker">{surface.badge}</span>
                  <span class="portal-gear-cat">{t(surface.category)}</span>
                </div>
                <h3 class="portal-gear-model">{surface.title}</h3>
                <p class="portal-gear-desc">{t(surface.highlights)}</p>
              </article>
            )}
          </For>
        </div>
      </section>

      {/* ── Connected Ecosystem ── */}
      <section class="portal-section">
        <div class="portal-section-head">
          <span class="portal-mono-kicker">CONNECTED ECOSYSTEM</span>
          <h2 class="portal-section-title">
            {locale() === 'ja'
              ? 'Creo ID と Unison でつながる Chronista エコシステム'
              : 'Connected across the Chronista & Unison creative ecosystem'}
          </h2>
        </div>

        <div class="portal-eco-grid">
          <For each={hubPortal.ecosystemApps}>
            {(app) => (
              <article class="creo-card portal-eco-card">
                <div class="portal-eco-head">
                  <div>
                    <h3 class="portal-card-title">{app.name}</h3>
                    <span class="portal-eco-role">{t(app.role)}</span>
                  </div>
                  <Show when={app.href}>
                    {(href) => (
                      <a
                        href={href()}
                        target="_blank"
                        rel="noopener noreferrer"
                        class="portal-inline-link"
                      >
                        {locale() === 'ja' ? '開く ↗' : 'Open ↗'}
                      </a>
                    )}
                  </Show>
                </div>
                <p class="portal-card-body">{t(app.summary)}</p>
              </article>
            )}
          </For>
        </div>
      </section>

      {/* ── Bottom CTA Banner ── */}
      <section class="creo-card portal-cta-banner">
        <div>
          <span class="portal-mono-kicker">GET STARTED</span>
          <h2 class="portal-cta-title">
            {locale() === 'ja'
              ? '今すぐブラウザから、または公式コミュニティ玄関を覗いてみる'
              : 'Jump into the Web Lobby or visit the community front door'}
          </h2>
          <p class="portal-card-body">
            {locale() === 'ja'
              ? 'インストール不要で `@chronista-club` の公開玄関を閲覧でき、Creo ID でサインインすればその場で公開 Channel に参加できます。'
              : 'Browse `@chronista-club` without an account, or sign in with Creo ID to claim your `@handle` and join Channels immediately.'}
          </p>
        </div>
        <div class="portal-cta-actions">
          <a
            href={hubPortal.webLobbyUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-btn-primary"
          >
            {locale() === 'ja' ? 'Web ロビーを開く ↗' : 'Open Web Lobby ↗'}
          </a>
          <a
            href={hubPortal.communityFrontDoorUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-btn-secondary"
          >
            {locale() === 'ja' ? '@chronista-club 玄関 ↗' : 'Visit @chronista-club ↗'}
          </a>
          <A href="/guide" class="portal-btn-secondary">
            {locale() === 'ja' ? '使い方ガイド →' : 'Quick Start Guide →'}
          </A>
        </div>
      </section>
    </div>
  )
}
