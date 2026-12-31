// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { For, Show } from 'solid-js'
import { hubPortal } from '../content/hub'
import { usePortal } from '../state/portal-store'

export default function Guide() {
  const { t, locale } = usePortal()

  return (
    <div class="portal-stack">
      <header class="portal-page-header">
        <span class="portal-mono-kicker">QUICK START &amp; INTEGRATION</span>
        <h1 class="portal-page-title">
          {locale() === 'ja' ? 'Chronista Hub 使い方ガイド' : 'Chronista Hub Quick Start & Guide'}
        </h1>
        <p class="portal-page-lead">{t(hubPortal.guide.intro)}</p>
      </header>

      <section class="portal-steps-grid">
        <For each={hubPortal.guide.quickSteps}>
          {(item) => (
            <article class="creo-card portal-step-card">
              <span class="portal-step-num">STEP {item.step}</span>
              <h2 class="portal-card-title">{t(item.title)}</h2>
              <p class="portal-card-body">{t(item.body)}</p>
              <Show when={item.code}>
                {(code) => (
                  <pre class="portal-code-block">
                    <code>{code()}</code>
                  </pre>
                )}
              </Show>
            </article>
          )}
        </For>
      </section>

      <section class="portal-stack-tight">
        <For each={hubPortal.guide.sections}>
          {(sec) => (
            <article class="creo-card portal-doc-card">
              <h2 class="portal-card-title">{t(sec.title)}</h2>
              <p class="portal-card-body">{t(sec.body)}</p>
              <ul class="portal-bullet-list">
                <For each={sec.bullets}>{(b) => <li>{t(b)}</li>}</For>
              </ul>
              <Show when={sec.code}>
                {(code) => (
                  <pre class="portal-code-block">
                    <code>{code()}</code>
                  </pre>
                )}
              </Show>
            </article>
          )}
        </For>
      </section>

      <section class="creo-card portal-doc-card">
        <h2 class="portal-card-title">
          {locale() === 'ja'
            ? '仕様書・アーキテクチャ設計・形式検証モデル'
            : 'Specifications, Architecture Docs & Formal Verification'}
        </h2>
        <p class="portal-card-body">
          {locale() === 'ja'
            ? 'Node Tree KDL 仕様、Unison ロビー状態機械、Lean 4 / Quint による公開範囲・認可境界の形式検証モデルは GitHub リポジトリの docs/ ディレクトリで公開しています。'
            : 'Full Node Tree KDL specifications, Unison lobby architecture docs, and Lean 4 / Quint formal verification models are published in the GitHub repository under docs/.'}
        </p>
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
            href={`${hubPortal.repoUrl}/tree/main/docs`}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-btn-secondary"
          >
            {locale() === 'ja' ? 'GitHub docs/ を開く ↗' : 'Browse GitHub docs/ ↗'}
          </a>
        </div>
      </section>
    </div>
  )
}
