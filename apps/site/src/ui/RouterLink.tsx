// Action: mem_1Cia9FmTvcNxGrjezeosV9
import { useHref, useLocation } from '@solidjs/router'
import type { JSX } from '@solidjs/web'
import { type Component, createMemo, omit } from 'solid-js'
import { normalizePortalPath } from '../lib/routes'

export interface AProps extends JSX.AnchorHTMLAttributes<HTMLAnchorElement> {
  href: string
}

export const A: Component<AProps> = (props) => {
  const rest = omit(props, 'href', 'children')
  const location = useLocation()
  const resolved = useHref(() => props.href)
  const isCurrent = createMemo(() => {
    const current = normalizePortalPath(location.pathname)
    const target = normalizePortalPath(props.href)
    return current !== null && current === target
  })

  return (
    <a
      href={resolved() || props.href}
      aria-current={isCurrent() ? 'page' : undefined}
      data-active={isCurrent() ? 'true' : undefined}
      {...rest}
    >
      {props.children}
    </a>
  )
}
