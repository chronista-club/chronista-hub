// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { For } from 'solid-js'
import { hubPortal } from '../content/hub'
import { usePortal } from '../state/portal-store'

export default function Privacy() {
  const { t, locale } = usePortal()

  return (
    <div class="portal-stack">
      <header class="portal-page-header">
        <span class="portal-mono-kicker">
          PRIVACY POLICY · UPDATED {hubPortal.privacy.updatedAt}
        </span>
        <h1 class="portal-page-title">
          {locale() === 'ja' ? 'プライバシーポリシー' : 'Privacy Policy'}
        </h1>
        <p class="portal-page-lead">{t(hubPortal.privacy.summary)}</p>
      </header>

      <section class="creo-card portal-doc-card">
        <h2 class="portal-card-title">
          {locale() === 'ja' ? '基本方針（利用者主導の公開範囲制御）' : 'Core Privacy Principles'}
        </h2>
        <ul class="portal-bullet-list">
          <For each={hubPortal.privacy.principles}>{(p) => <li>{t(p)}</li>}</For>
        </ul>
      </section>

      <section class="portal-section">
        <div class="portal-section-head">
          <span class="portal-mono-kicker">AUTHENTICATION, DATA &amp; OS PERMISSIONS</span>
          <h2 class="portal-section-title">
            {locale() === 'ja'
              ? '取り扱うデータ・公開範囲・OS 権限の詳細'
              : 'Authentication, Visibility Controls & OS Permissions'}
          </h2>
        </div>

        <div class="portal-eco-grid">
          <For each={hubPortal.privacy.permissions}>
            {(perm) => (
              <article class="creo-card portal-doc-card">
                <h3 class="portal-card-title">{t(perm.title)}</h3>
                <p class="portal-card-body">
                  <strong>{locale() === 'ja' ? '利用目的: ' : 'Purpose: '}</strong>
                  {t(perm.purpose)}
                </p>
                <p class="portal-card-body">{t(perm.detail)}</p>
              </article>
            )}
          </For>
        </div>
      </section>

      <section class="creo-card portal-doc-card">
        <h2 class="portal-card-title">
          {locale() === 'ja' ? '提供元・お問い合わせ・データ削除窓口' : 'Publisher, Inquiries & Data Deletion'}
        </h2>
        <p class="portal-card-body">{t(hubPortal.privacy.contactNote)}</p>
        <div class="portal-cta-actions">
          <a
            href={hubPortal.contactUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="portal-btn-secondary"
          >
            {locale() === 'ja' ? 'お問い合わせフォーム (ANYCREATIVE) ↗' : 'Contact ANYCREATIVE ↗'}
          </a>
        </div>
      </section>
    </div>
  )
}
