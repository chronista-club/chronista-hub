// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { CUEdgeShell, CUPageShell } from '@chronista-club/creo-ui/shells'
import { useLocation } from '@solidjs/router'
import type { JSX } from '@solidjs/web'
import { createEffect } from 'solid-js'
import { pageTitleForPath } from '../lib/routes'
import { usePortal } from '../state/portal-store'
import Footer from './Footer'
import Header from './Header'

export default function PortalShell(props: { children?: JSX.Element }) {
  const location = useLocation()
  const { locale } = usePortal()

  createEffect(
    () => [location.pathname, locale()] as const,
    ([pathname, currentLocale]) => {
      if (typeof document !== 'undefined') {
        document.title = pageTitleForPath(pathname, currentLocale)
      }
      if (typeof window !== 'undefined') {
        window.scrollTo({ top: 0 })
      }
    },
  )

  return (
    <CUEdgeShell
      class="portal-shell"
      upEdgeSpan="full"
      downEdgeSpan="full"
      upEdge={<Header />}
      downEdge={<Footer />}
    >
      <CUPageShell maxWidth="1120px" class="portal-page">
        <main id="main" class="portal-main">
          {props.children}
        </main>
      </CUPageShell>
    </CUEdgeShell>
  )
}
