// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { For, Show } from 'solid-js'
import { hubPortal } from '../content/hub'
import { usePortal } from '../state/portal-store'

export default function Terms() {
  const { t, locale } = usePortal()

  return (
    <div class="portal-stack">
      <header class="portal-page-header">
        <span class="portal-mono-kicker">
          TERMS OF USE / EULA · VERSION {hubPortal.terms.version} · UPDATED {hubPortal.terms.updatedAt}
        </span>
        <h1 class="portal-page-title">
          {locale() === 'ja' ? '利用規約（EULA）' : 'Terms of Use (EULA)'}
        </h1>
        <p class="portal-page-lead">{t(hubPortal.terms.summary)}</p>
      </header>

      <div class="portal-stack">
        <For each={hubPortal.terms.articles}>
          {(article) => (
            <section class="creo-card portal-doc-card">
              <h2 class="portal-card-title">{t(article.title)}</h2>
              <p class="portal-card-body">{t(article.body)}</p>
              <Show when={article.bullets && article.bullets.length > 0}>
                <ul class="portal-bullet-list">
                  <For each={article.bullets}>{(b) => <li>{t(b)}</li>}</For>
                </ul>
              </Show>
            </section>
          )}
        </For>
      </div>

      <section class="creo-card portal-doc-card">
        <h2 class="portal-card-title">
          {locale() === 'ja' ? '通報・お問い合わせ窓口' : 'Reports & Inquiries'}
        </h2>
        <p class="portal-card-body">{t(hubPortal.terms.contactNote)}</p>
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
