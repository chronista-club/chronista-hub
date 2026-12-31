// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { For } from 'solid-js'
import { hubPortal } from '../content/hub'
import { usePortal } from '../state/portal-store'

export default function Support() {
  const { t, locale } = usePortal()

  return (
    <div class="portal-stack">
      <header class="portal-page-header">
        <span class="portal-mono-kicker">SUPPORT &amp; SYSTEM REQUIREMENTS</span>
        <h1 class="portal-page-title">
          {locale() === 'ja' ? 'サポート & よくある質問' : 'Support & FAQ'}
        </h1>
        <p class="portal-page-lead">{t(hubPortal.support.intro)}</p>
      </header>

      <section class="creo-card portal-doc-card">
        <h2 class="portal-card-title">
          {locale() === 'ja' ? '動作環境・対応プラットフォーム' : 'System Requirements & Platforms'}
        </h2>
        <dl class="portal-req-grid">
          <For each={hubPortal.support.requirements}>
            {(req) => (
              <div class="portal-req-item">
                <dt>{t(req.label)}</dt>
                <dd>{t(req.value)}</dd>
              </div>
            )}
          </For>
        </dl>
      </section>

      <section class="portal-section">
        <div class="portal-section-head">
          <span class="portal-mono-kicker">FREQUENTLY ASKED QUESTIONS</span>
          <h2 class="portal-section-title">
            {locale() === 'ja' ? 'よくある質問とトラブルシューティング' : 'Troubleshooting & FAQ'}
          </h2>
        </div>

        <div class="portal-stack-tight">
          <For each={hubPortal.support.faqs}>
            {(item) => (
              <article class="creo-card portal-doc-card">
                <h3 class="portal-card-title">{t(item.q)}</h3>
                <p class="portal-card-body">{t(item.a)}</p>
              </article>
            )}
          </For>
        </div>
      </section>

      <section class="portal-eco-grid">
        <article class="creo-card portal-doc-card">
          <span class="portal-mono-kicker">OFFICIAL SUPPORT</span>
          <h2 class="portal-card-title">
            {locale() === 'ja' ? 'お問い合わせ（ANYCREATIVE, K.K.）' : 'Direct Support Inquiry'}
          </h2>
          <p class="portal-card-body">
            {locale() === 'ja'
              ? 'サインイン・アカウント削除・App Store 配信アプリに関するサポート、団体（Organization）利用のお問い合わせはこちらからご連絡ください。'
              : 'For sign-in assistance, account deletion requests, App Store support, or Organization inquiries, reach out to ANYCREATIVE, K.K.'}
          </p>
          <div class="portal-cta-actions">
            <a
              href={hubPortal.contactUrl}
              target="_blank"
              rel="noopener noreferrer"
              class="portal-btn-primary"
            >
              {locale() === 'ja' ? 'お問い合わせ窓口を開く ↗' : 'Contact Support ↗'}
            </a>
          </div>
        </article>

        <article class="creo-card portal-doc-card">
          <span class="portal-mono-kicker">OPEN SOURCE &amp; FEEDBACK</span>
          <h2 class="portal-card-title">GitHub Issues</h2>
          <p class="portal-card-body">
            {locale() === 'ja'
              ? 'バグ報告、機能要望、Rust SDK（chronista-hub-sdk）や Unison プロトコルに関する技術的な質問は GitHub Issues で受け付けています。'
              : 'Report bugs, request features, or ask technical questions about chronista-hub-sdk and the Unison protocol on GitHub Issues.'}
          </p>
          <div class="portal-cta-actions">
            <a
              href={hubPortal.issuesUrl}
              target="_blank"
              rel="noopener noreferrer"
              class="portal-btn-secondary"
            >
              {locale() === 'ja' ? 'GitHub Issues を開く ↗' : 'Open GitHub Issues ↗'}
            </a>
          </div>
        </article>
      </section>
    </div>
  )
}
