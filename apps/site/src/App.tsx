// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { EditorHostProvider, EditorLayer } from '@chronista-club/creo-ui-editor-host'
import { createRouter } from '@solidjs/router'
import type { JSX } from '@solidjs/web'
import PortalShell from './layout/PortalShell'
import { resolveEditorLinkOptions } from './lib/editorLink'
import Guide from './pages/Guide'
import Home from './pages/Home'
import NotFound from './pages/NotFound'
import Privacy from './pages/Privacy'
import Support from './pages/Support'
import Terms from './pages/Terms'
import { PortalProvider } from './state/portal-store'

function currentEditorLink() {
  const protocol = typeof location !== 'undefined' ? location.protocol : undefined
  const host = typeof location !== 'undefined' ? location.host : undefined
  return resolveEditorLinkOptions(import.meta.env.DEV, protocol, host)
}

function Root(props: { children?: JSX.Element }) {
  return (
    <EditorHostProvider
      config={{
        localStorageNamespace: 'hub-portal',
        link: currentEditorLink(),
      }}
    >
      <PortalProvider>
        <PortalShell>{props.children}</PortalShell>
      </PortalProvider>
      <EditorLayer appName="hub-portal" />
    </EditorHostProvider>
  )
}

const Router = createRouter({
  routes: [
    { path: '/', component: Home },
    { path: '/guide', component: Guide },
    { path: '/terms', component: Terms },
    { path: '/privacy', component: Privacy },
    { path: '/support', component: Support },
    { path: '*404', component: NotFound },
  ],
})

export default function App() {
  return <Router>{(props) => <Root>{props.children}</Root>}</Router>
}
