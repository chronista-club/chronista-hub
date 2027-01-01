// Action: mem_1Cia9FmTvcNxGrjezeosV9 (Playbook: mem_1Cia9Dpb8e1DeUTYpzKAT6)
// Shared data contract for Unison / Chronista product portals ({{app}}.anycreative.tech).

export type Locale = 'ja' | 'en'

export interface LocalizedText {
  ja: string
  en: string
}

export interface DownloadAction {
  id: 'web-lobby' | 'app-store' | 'mac-dmg'
  label: LocalizedText
  sublabel: LocalizedText
  badge?: LocalizedText
  href: string | null
  available: boolean
  primary: boolean
}

export interface PortalPillar {
  id: string
  eyebrow: string
  title: LocalizedText
  body: LocalizedText
  highlights: LocalizedText[]
}

export interface PortalSurface {
  id: string
  badge: string
  title: string
  category: LocalizedText
  highlights: LocalizedText
}

export interface EcosystemApp {
  id: string
  name: string
  role: LocalizedText
  summary: LocalizedText
  href?: string
}

export interface GuideStep {
  step: string
  title: LocalizedText
  body: LocalizedText
  code?: string
}

export interface GuideSection {
  id: string
  title: LocalizedText
  body: LocalizedText
  bullets: LocalizedText[]
  code?: string
}

export interface PermissionDisclosure {
  id: string
  title: LocalizedText
  purpose: LocalizedText
  detail: LocalizedText
}

export interface TermsArticle {
  id: string
  title: LocalizedText
  body: LocalizedText
  bullets?: LocalizedText[]
}

export interface FaqItem {
  q: LocalizedText
  a: LocalizedText
}

export interface PortalSpec {
  slug: string
  domain: string
  appName: string
  conceptName: string
  publisher: string
  corporateUrl: string
  contactUrl: string
  repoUrl: string
  issuesUrl: string
  webLobbyUrl: string
  communityFrontDoorUrl: string
  hero: {
    eyebrow: LocalizedText
    tagline: LocalizedText
    lead: LocalizedText
    motto: string
    platforms: LocalizedText
  }
  pillars: PortalPillar[]
  surfaces: PortalSurface[]
  ecosystemApps: EcosystemApp[]
  guide: {
    intro: LocalizedText
    quickSteps: GuideStep[]
    sections: GuideSection[]
  }
  terms: {
    updatedAt: string
    version: string
    summary: LocalizedText
    articles: TermsArticle[]
    contactNote: LocalizedText
  }
  privacy: {
    updatedAt: string
    summary: LocalizedText
    principles: LocalizedText[]
    permissions: PermissionDisclosure[]
    contactNote: LocalizedText
  }
  support: {
    intro: LocalizedText
    requirements: {
      label: LocalizedText
      value: LocalizedText
    }[]
    faqs: FaqItem[]
  }
}
