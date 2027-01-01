// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { usePortal } from '../state/portal-store'
import { A } from '../ui/RouterLink'

export default function NotFound() {
  const { locale } = usePortal()

  return (
    <section class="creo-card portal-doc-card">
      <span class="portal-mono-kicker">404 · NOT FOUND</span>
      <h1 class="portal-card-title">
        {locale() === 'ja' ? 'ページが見つかりませんでした' : 'Page not found'}
      </h1>
      <p class="portal-card-body">
        {locale() === 'ja'
          ? 'URL をご確認いただくか、トップページから目的のセクションへ移動してください。'
          : 'Please check the URL or return to the Chronista Hub overview page.'}
      </p>
      <div class="portal-cta-actions">
        <A href="/" class="portal-btn-primary">
          {locale() === 'ja' ? 'トップへ戻る →' : 'Back to Overview →'}
        </A>
      </div>
    </section>
  )
}
