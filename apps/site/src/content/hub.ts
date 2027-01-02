// Action: mem_1Cia9FmTvcNxGrjezeosV9 (Playbook: mem_1Cia9Dpb8e1DeUTYpzKAT6)
import type { DownloadAction, PortalSpec } from './schema'

export const WEB_LOBBY_URL = 'https://hub.chronista.club'

/**
 * App Store 公開 URL が確定したらこの 1 定数を差し替えるだけで
 * ポータル全体の App Store ボタン（iPhone / iPad / Apple Vision Pro）が自動で有効化される。
 */
export const APP_STORE_URL: string | null = null

/**
 * macOS デスクトップ版 (.dmg) の直接配布 URL が確定したらこの 1 定数を差し替えるだけで
 * ポータル全体の Mac 版ボタンが自動で有効化される。
 */
export const MAC_DMG_URL: string | null = null

export interface DownloadOverrides {
  webLobbyUrl?: string
  appStoreUrl?: string | null
  macDmgUrl?: string | null
}

export function resolveDownloads(overrides: DownloadOverrides = {}): DownloadAction[] {
  const webUrl = (overrides.webLobbyUrl ?? WEB_LOBBY_URL).trim()
  const rawStore = overrides.appStoreUrl !== undefined ? overrides.appStoreUrl : APP_STORE_URL
  const rawMac = overrides.macDmgUrl !== undefined ? overrides.macDmgUrl : MAC_DMG_URL

  const storeReady = Boolean(rawStore && rawStore.trim().length > 0)
  const macReady = Boolean(rawMac && rawMac.trim().length > 0)

  return [
    {
      id: 'web-lobby',
      label: {
        ja: 'Web ロビーを開く',
        en: 'Open Web Lobby',
      },
      sublabel: {
        ja: 'hub.chronista.club · Creo ID ですぐ参加 · インストール不要',
        en: 'hub.chronista.club · Instant Creo ID access · Zero install',
      },
      href: webUrl,
      available: true,
      primary: true,
    },
    {
      id: 'app-store',
      label: {
        ja: 'App Store (iPhone / iPad / Vision Pro)',
        en: 'App Store (iPhone / iPad / Vision Pro)',
      },
      sublabel: {
        ja: storeReady
          ? 'iOS 17+ · iPadOS · visionOS 2+ ネイティブ配信'
          : 'iOS · iPadOS · visionOS 版は公開準備中',
        en: storeReady
          ? 'Native app for iOS 17+, iPadOS, and visionOS 2+'
          : 'iOS, iPadOS, and visionOS Store release in preparation',
      },
      badge: storeReady
        ? undefined
        : {
            ja: 'Coming Soon',
            en: 'Coming Soon',
          },
      href: storeReady ? rawStore!.trim() : null,
      available: storeReady,
      primary: false,
    },
    {
      id: 'mac-dmg',
      label: {
        ja: 'Mac 版 (macOS デスクトップ)',
        en: 'Mac Desktop (.dmg)',
      },
      sublabel: {
        ja: macReady
          ? 'Apple Silicon · メニューバー常駐 · QUIC 直結ロビー'
          : 'Apple Silicon · メニューバー常駐版は配布準備中',
        en: macReady
          ? 'Apple Silicon · Menu bar resident · Direct QUIC lobby'
          : 'Apple Silicon menu bar resident edition in preparation',
      },
      badge: macReady
        ? undefined
        : {
            ja: 'Coming Soon',
            en: 'Coming Soon',
          },
      href: macReady ? rawMac!.trim() : null,
      available: macReady,
      primary: false,
    },
  ]
}

export const hubPortal: PortalSpec = {
  slug: 'hub',
  domain: 'hub.anycreative.tech',
  appName: 'Chronista Hub',
  conceptName: 'Hub',
  publisher: 'ANYCREATIVE, K.K.',
  corporateUrl: 'https://anycreative.tech',
  contactUrl: 'https://anycreative.tech/contact',
  repoUrl: 'https://github.com/chronista-club/chronista-hub',
  issuesUrl: 'https://github.com/chronista-club/chronista-hub/issues',
  webLobbyUrl: WEB_LOBBY_URL,
  communityFrontDoorUrl: 'https://hub.chronista.club/@chronista-club',

  hero: {
    eyebrow: {
      ja: 'Unison Presence, Channels & Public Front Door',
      en: 'Unison Presence, Channels & Public Front Door',
    },
    tagline: {
      ja: '人とマシンと場の、息遣いのインデックス。',
      en: 'A living index of people, machines, and shared channels.',
    },
    lead: {
      ja: 'Chronista Hub は、共通アカウント Creo ID（@handle）を軸に、仲間の在席気配（People）、稼働マシン（Machines）、会話チャンネル（Channels）、個人や団体の公開玄関（/@handle）を単一の QUIC プロトコルでつなぐロビーです。',
      en: 'Chronista Hub brings human presence (@handle), active machines (agent@machine), persistent channels (#slug), and public front doors (/@handle) together over a single club-unison QUIC connection.',
    },
    motto: 'People · Machines · Channels · Front Door',
    platforms: {
      ja: 'Web (hub.chronista.club) / iPhone · iPad · Apple Vision Pro / macOS メニューバー常駐 / Rust SDK',
      en: 'Web (hub.chronista.club) / iPhone · iPad · Apple Vision Pro / macOS Menu Bar / Rust SDK',
    },
  },

  pillars: [
    {
      id: 'intentional-presence',
      eyebrow: '01 · 4-Level Presence & Visibility Preview',
      title: {
        ja: '「誰にどう見えているか」がひと目でわかる在席気配',
        en: 'Intentional Presence with Transparent Visibility Control',
      },
      body: {
        ja: '在席ステータスは「オフ」「自分のみ」「指定公開（参加 Organization・Channel 限定）」「全体公開」の 4 段階で本人が明示的に選択。2 軸リングドットと公開見え方サマリにより、意図しない範囲へ気配や一言が漏れることがありません。',
        en: 'Choose from four explicit visibility scopes—Off, Only Me, Selected Groups (joined Organizations & Channels), or Public. A two-axis ring indicator and live exposure summary always show exactly who can see your status.',
      },
      highlights: [
        {
          ja: 'Lean 4 定理証明と Quint 状態機械モデル検査で公開範囲・即時失効の安全性を検証済み',
          en: 'Audience scoping and instant revocation invariants formally verified with Lean 4 and Quint',
        },
        {
          ja: '初回は参加グループ限定の「指定公開」から始まり、端末をまたいで設定と既読位置を保持',
          en: 'Sensible group-scoped defaults with persistent preferences and read cursors across devices',
        },
      ],
    },
    {
      id: 'people-and-machines',
      eyebrow: '02 · People × Machines × Channels',
      title: {
        ja: '人とマシンエージェントが、同じ Channel で自然に協働',
        en: 'Humans and Machine Agents Side by Side in One Channel',
      },
      body: {
        ja: '開発マシンや常駐ノードを Machines として登録し、稼働中の Lane・エンドポイント・QUIC Relay 直結状態をリアルタイムに一覧。Channel から宛先チップ（→ @machine）を選んで話しかければ、マシン上のエージェントと同じストリームで対話できます。',
        en: 'Inspect online machines, active lanes, and direct QUIC Relay reachability in real time. Address any enrolled machine directly from a Channel chip (→ @machine) and receive replies in the same persistent stream.',
      },
      highlights: [
        {
          ja: 'iPhone・iPad・Apple Vision Pro・Mac・Web のすべてが単一の club-unison プロトコルで直結',
          en: 'Unified club-unison protocol across iPhone, iPad, Apple Vision Pro, Mac, and Web browsers',
        },
        {
          ja: 'agent@<handle> / node_id のワンクリックコピーと所有 Machine の Channel 参加管理を内蔵',
          en: 'One-click address copy and instant Channel enrollment for your registered machines',
        },
      ],
    },
    {
      id: 'public-front-door',
      eyebrow: '03 · Public Front Door (/@handle)',
      title: {
        ja: '名義の看板と公開 Channel を、すりガラスなしで開く玄関',
        en: 'Clean Public Front Doors at hub.chronista.club/@handle',
      },
      body: {
        ja: '個人も団体（Organization）も `@handle` ひとつで公開プロフィール玄関を持てます。自己紹介・リンク集・公開 Channel・Follow・1 対 1 の声かけ窓口をセクション単位のトグルで出し入れでき、公開 Channel はアプリ未導入のブラウザからでもその場で読めます。',
        en: 'Every person and organization gets a clean front door at hub.chronista.club/@handle. Toggle bio, pinned links, public Channels, Follow, and 1-on-1 direct contact sections individually—readable instantly on the Web.',
      },
      highlights: [
        {
          ja: 'OFF にしたセクションはレスポンス自体から除外され、「部屋名だけ見せて中身を隠す」曖昧さゼロ',
          en: 'Disabled sections are omitted at the protocol level—no frosted-glass ambiguity',
        },
        {
          ja: 'Creo UI 6 スタイル × Light / Dark / System のテーマ切替に全プラットフォームで対応',
          en: 'Consistent Creo UI 6 theme families across Web, Apple spatial/mobile, and Desktop surfaces',
        },
      ],
    },
  ],

  surfaces: [
    {
      id: 'people',
      badge: '@handle',
      title: 'People & Presence',
      category: { ja: '在席・プロフィール', en: 'Human Presence' },
      highlights: {
        ja: '2 軸リングドットで接続状態と公開範囲を表現。ワンタップで相手の一言や公開玄関 /@handle を開けます。',
        en: 'Two-axis ring indicator for connection and visibility scope, with quick profile popover and /@handle link.',
      },
    },
    {
      id: 'machines',
      badge: 'agent@<handle>',
      title: 'Machines & QUIC Relay',
      category: { ja: 'マシン・エージェント', en: 'Nodes & Agents' },
      highlights: {
        ja: '所有・共有マシンの死活（connected / grace / offline）、稼働 Lanes、Relay 到達性を詳細ビューで確認。',
        en: 'Inspect machine liveness, active lanes, endpoints, and QUIC Relay reachability in a dedicated detail view.',
      },
    },
    {
      id: 'channels',
      badge: '@handle#slug',
      title: 'Channels',
      category: { ja: '会話ストリーム', en: 'Persistent Streams' },
      highlights: {
        ja: '招待制の非公開 Channel と誰でも読める公開 Channel の明快な二択。Machine Agent への宛先指定にも対応。',
        en: 'Clear binary choice between private member Channels and public Channels, with built-in Machine Agent targeting.',
      },
    },
    {
      id: 'organizations',
      badge: '@org',
      title: 'Organizations',
      category: { ja: '団体名義・ロール', en: 'Shared Identity' },
      highlights: {
        ja: 'チームや倶楽部の共有名義で公開玄関や公開 Channel を運営。owner / admin / member の権限を厳密に分離。',
        en: 'Operate shared front doors and Channels under an organization handle with owner, admin, and member roles.',
      },
    },
    {
      id: 'front-door',
      badge: '/@handle',
      title: 'Public Front Door',
      category: { ja: '公開玄関ページ', en: 'Web Profile & Entry' },
      highlights: {
        ja: 'Follow・公開 Channel 参加・1 対 1 窓口・導出 Activity Stream をトグルひとつで自在に構成。',
        en: 'Toggle Follow, public Channels, 1-on-1 contact, and derived Activity Stream on your public Web page.',
      },
    },
    {
      id: 'apple-lobby',
      badge: 'iOS · iPadOS · visionOS',
      title: 'Apple Native Lobby',
      category: { ja: 'モバイル & 空間 UI', en: 'Mobile & Spatial UI' },
      highlights: {
        ja: 'SwiftUI + CreoUI + Rust UniFFI コア。iPhone の片手操作から Apple Vision Pro のグラス空間ウインドウまで最適化。',
        en: 'Built with SwiftUI, CreoUI, and Rust UniFFI—tailored from compact iPhone sheets to Apple Vision Pro glass windows.',
      },
    },
    {
      id: 'desktop-lobby',
      badge: 'macOS',
      title: 'Menu Bar Desktop',
      category: { ja: 'デスクトップ常駐', en: 'Desktop Resident' },
      highlights: {
        ja: 'ウインドウを閉じてもメニューバー（トレイ）で静かに QUIC 接続と在席を維持し、いつでも即座に呼び出せます。',
        en: 'Stays quietly connected in the macOS menu bar when closed so your presence and Channels stay live.',
      },
    },
    {
      id: 'web-lobby',
      badge: 'WSS / WebTransport',
      title: '100% Unison Web',
      category: { ja: 'ブラウザ直結', en: 'Zero-Install Browser' },
      highlights: {
        ja: 'SSR 対応でリンクプレビューも高速。ブラウザからもネイティブと同じ Unison チャネルへ直接接続します。',
        en: 'SSR-backed shell with strict CSP (`script-src \'self\'`) talking directly to Unison over WebSocket Mux or WebTransport.',
      },
    },
  ],

  ecosystemApps: [
    {
      id: 'vantage-point',
      name: 'Vantage Point',
      role: { ja: 'AI 協働開発環境・Machine ノード連携', en: 'AI Development Cockpit & Machine Node Host' },
      summary: {
        ja: '開発マシンの repo / lane を Hub の Machines へ投影し、外出先の iPhone や Web ロビーから進捗確認やエージェント対話を実現。',
        en: 'Projects local development machines and lanes onto Chronista Hub so you can stay connected with your agents from anywhere.',
      },
      href: 'https://anycreative.tech/projects/vantage-point',
    },
    {
      id: 'creo-memories',
      name: 'Creo Memories & Creo ID',
      role: { ja: '共通 ID 基盤・外部脳 SSOT', en: 'Unified Identity & External Brain SSOT' },
      summary: {
        ja: 'OAuth2 + PKCE による共通サインインと、公開玄関 /@handle へ投影される活動の正本を担います。',
        en: 'Provides passwordless/PKCE single sign-on across Chronista apps and serves as the source of truth for published activities.',
      },
      href: 'https://anycreative.tech',
    },
    {
      id: 'lnx',
      name: 'Lnx Create (lnx)',
      role: { ja: 'シグナルハブ・MIDI / USB 機材調停', en: 'Signal Hub & Physical Controller Leasing' },
      summary: {
        ja: '物理コントローラーと表現ツール群を低遅延 QUIC でつなぐ兄弟ハブ。Unison エコシステムの制作現場を支えます。',
        en: 'Unison sibling hub managing conflict-free MIDI/USB controller leasing and QR pairing across Mac and iPad.',
      },
      href: 'https://lnx.anycreative.tech',
    },
    {
      id: 'chronista-club',
      name: '@chronista-club / @anycreative',
      role: { ja: '公式公開玄関・コミュニティ', en: 'Official Public Front Doors' },
      summary: {
        ja: 'Web ロビー上で稼働中の 2 枚看板。最新のお知らせ、公開 Channel、1 対 1 の声かけ窓口にブラウザから直接アクセスできます。',
        en: 'Live public front doors on hub.chronista.club featuring announcements, public Channels, and direct contact.',
      },
      href: 'https://hub.chronista.club/@chronista-club',
    },
  ],

  guide: {
    intro: {
      ja: 'Chronista Hub はブラウザ（hub.chronista.club）でもネイティブアプリでも、同じ Creo ID で 3 ステップですぐに始められます。',
      en: 'Get started in three quick steps on the Web (hub.chronista.club) or in the native Apple and Mac apps using one Creo ID.',
    },
    quickSteps: [
      {
        step: '01',
        title: {
          ja: 'Creo ID でサインインし、自分の `@handle` を決める',
          en: 'Sign In with Creo ID and Claim Your `@handle`',
        },
        body: {
          ja: '「Creo ID で続ける」からサインインします。初回のみ `@handle` のオンボーディング画面が開き、3 単語フレーズ候補または任意の英数字・ハイフンで自分専用のアドレス（hub.chronista.club/@handle）を確定します。',
          en: 'Click "Continue with Creo ID" to sign in. On first launch, pick a suggested three-word handle or enter your own to claim your canonical address at hub.chronista.club/@handle.',
        },
      },
      {
        step: '02',
        title: {
          ja: '右上のステータスピルから在席の公開範囲と一言を整える',
          en: 'Set Your Presence Scope and Status Note',
        },
        body: {
          ja: 'ヘッダ右上の `@handle` ピルを開くと、在席の公開範囲（オフ / 自分のみ / 指定公開 / 全体公開）と一言メモを更新できます。カード下部の「公開見え方サマリ」で、他のメンバーからどう見えているかをその場で確認できます。',
          en: 'Tap your `@handle` status pill in the top bar to set your visibility (Off, Only Me, Selected Groups, or Public) and a short note, complete with a live summary of what others see.',
        },
      },
      {
        step: '03',
        title: {
          ja: 'Channel に参加し、仲間や Machine Agent とやり取りする',
          en: 'Join Channels and Talk with People or Machine Agents',
        },
        body: {
          ja: '公開玄関（例: hub.chronista.club/@chronista-club）から公開 Channel へワンクリックで参加したり、自分の Organization / Channel を作成できます。マシンが在籍する Channel では `→ @machine` チップを選んでエージェントへ直接メッセージを送れます。',
          en: 'Join public Channels from front doors like /@chronista-club or create your own. In Channels with enrolled machines, tap the `→ @machine` chip to message an agent directly.',
        },
      },
    ],
    sections: [
      {
        id: 'front-door-settings',
        title: {
          ja: '公開玄関（`/@handle`）のカスタマイズ',
          en: 'Customizing Your Public Front Door (`/@handle`)',
        },
        body: {
          ja: 'Web ロビー（hub.chronista.club）の玄関エディタから、あなたの公開プロフィールに表示する要素をきめ細かく切り替えられます。',
          en: 'Configure exactly what appears on your public Web profile at hub.chronista.club/@handle.',
        },
        bullets: [
          {
            ja: '自己紹介（最大 500 文字）と `https://` リンク集（最大 10 件）を登録',
            en: 'Add a bio (up to 500 characters) and up to 10 HTTPS pinned links',
          },
          {
            ja: 'Follow 受付・公開 Channel 一覧・1 対 1 窓口・在席表示・Activity 表示の 5 トグルを個別制御',
            en: 'Independently toggle Follow, Public Channels, Direct Contact, Presence, and Activity sections',
          },
        ],
      },
      {
        id: 'rust-sdk-unison',
        title: {
          ja: 'Rust SDK（`chronista-hub-sdk`）と Machine 接続',
          en: 'Rust SDK (`chronista-hub-sdk`) & Machine Federation',
        },
        body: {
          ja: 'Chronista Hub のサーバーとクライアントコアは Rust + club-unison（QUIC / WebSocket Mux）で実装されており、自作ツールや常駐デーモンからも同じ型安全なプロトコルで接続できます。',
          en: 'Built in Rust on club-unison (QUIC & WebSocket Mux), Chronista Hub exposes a unified protocol for custom tools, daemons, and SDK integrations.',
        },
        bullets: [
          {
            ja: 'Node Tree メタレジストリ仕様（docs/spec/node-tree.kdl）と Lean 4 / Quint 検証モデルをリポジトリで公開',
            en: 'Full Node Tree KDL specification and Lean 4 / Quint formal models included in the repository',
          },
          {
            ja: 'モバイル・デスクトップ共通のヘッドレス状態エンジン（chronista-hub-lobby-core）による一貫した再接続・既読管理',
            en: 'Shared headless Rust engine (`chronista-hub-lobby-core`) powers reconnection and read-cursor sync across surfaces',
          },
        ],
      },
    ],
  },

  terms: {
    updatedAt: '2027-01-01',
    version: '1.0',
    summary: {
      ja: '本利用規約（EULA）は、ANYCREATIVE, K.K. が提供する Chronista Hub（iOS・iPadOS・visionOS・macOS・Web ロビーおよび関連プロトコル）の利用条件を定めます。不適切な投稿や迷惑行為に対してゼロトレランス方針を採り、利用者による通報・ブロック・基本フィルタと 24 時間以内の対応を行います。',
      en: 'These Terms of Use (EULA) govern your access to Chronista Hub across iOS, iPadOS, visionOS, macOS, the Web Lobby, and related services provided by ANYCREATIVE, K.K. We enforce a zero-tolerance policy against objectionable content and abusive users, backed by in-app reporting, blocking, basic filtering, and 24-hour moderation review.',
    },
    articles: [
      {
        id: 'zero-tolerance',
        title: {
          ja: '1. 不適切投稿・迷惑行為へのゼロトレランス方針',
          en: '1. Zero-Tolerance Policy for Objectionable Content & Abuse',
        },
        body: {
          ja: 'Chronista Hub では、不快・有害なコンテンツの投稿および他者を傷つける行為を一切容認しません。以下の行為・投稿は禁止されます。',
          en: 'Chronista Hub has zero tolerance for objectionable content or abusive behavior. The following are strictly prohibited:',
        },
        bullets: [
          {
            ja: '嫌がらせ、脅迫、誹謗中傷、ストーキング、プライバシー侵害',
            en: 'Harassment, threats, defamation, stalking, or invasion of privacy',
          },
          {
            ja: '人種・民族・宗教・性別・性的指向・障がい等に基づく差別やヘイトスピーチ',
            en: 'Hate speech or discrimination based on race, ethnicity, religion, gender, sexual orientation, disability, or similar traits',
          },
          {
            ja: '児童性的虐待コンテンツ（CSAM）、自傷・自殺の教唆、違法行為の勧誘',
            en: 'Child sexual abuse material (CSAM), incitement to self-harm or suicide, or illegal activity',
          },
          {
            ja: 'スパム、連投、なりすまし、フィッシング、不正アクセスやマルウェア配布',
            en: 'Spam, flooding, impersonation, phishing, unauthorized access, or malware distribution',
          },
          {
            ja: '著作権・商標権・営業秘密など第三者の権利を侵害するコンテンツ',
            en: 'Content that infringes copyrights, trademarks, trade secrets, or other third-party rights',
          },
        ],
      },
      {
        id: 'safety-controls',
        title: {
          ja: '2. 通報・ブロック・自動フィルタ機能',
          en: '2. Reporting, Blocking & Content Filtering',
        },
        body: {
          ja: 'すべての利用者は、アプリ内および Web ロビー上で次の安全機能をいつでも利用できます。',
          en: 'Every user has direct access to the following safety controls inside the apps and Web Lobby:',
        },
        bullets: [
          {
            ja: '通報機能: 公開・非公開 Channel のメッセージや他ユーザーのプロフィールから理由を選択して通報できます。通報されたメッセージは通報者の画面から即座に非表示になります。',
            en: 'Report: Submit a report with a reason directly from any message or user profile. Reported messages are immediately hidden from your view.',
          },
          {
            ja: 'ブロック機能: 任意のユーザーを双方向でブロックできます。ブロックすると双方のメッセージ・在席表示が非表示になり、新規 1 対 1 窓口・招待・Follow が遮断されます。ブロック一覧と解除は設定・プロフィールから行えます。',
            en: 'Block: Bidirectionally block any user. Messages and presence are hidden in both directions, and direct contact, invites, and follows are blocked. Manage or unblock users anytime in Settings or Profile.',
          },
          {
            ja: '基本フィルタ: 制御文字や表示偽装文字（BiDi 制御文字）、過度な結合文字（Zalgo 等）、重大禁止語・管理者が設定した禁止語、および短時間の連投をサーバー側で自動的に拒否します。',
            en: 'Basic Filtering: The server automatically filters disallowed control and BiDi spoofing characters, excessive combining-mark floods, severe prohibited phrases, configured blocklist terms, and rapid message flooding.',
          },
        ],
      },
      {
        id: 'moderation-sla',
        title: {
          ja: '3. 24 時間以内の確認・削除・利用停止措置',
          en: '3. 24-Hour Review, Removal & Ejection',
        },
        body: {
          ja: 'ANYCREATIVE, K.K. は受け付けた通報を原則 24 時間以内に確認します。本規約違反が認められた場合、事前通知なく該当コンテンツの削除、投稿権限の制限、またはアカウントの利用停止・追放措置を講じることがあります。',
          en: 'ANYCREATIVE, K.K. reviews abuse reports within 24 hours. When a violation is confirmed, we may remove offending content, restrict posting privileges, or suspend and eject the violating account without prior notice.',
        },
      },
      {
        id: 'account-and-data',
        title: {
          ja: '4. アカウント・データ削除および同意の更新',
          en: '4. Accounts, Deletion & Updates to These Terms',
        },
        body: {
          ja: 'Chronista Hub のアカウントとデータは、iOS・visionOS アプリ内または Web 設定画面（hub.chronista.club/settings）からいつでも削除できます。共通の Creo ID 本体は他の Chronista アプリ向けに保持されます。規約を更新する場合は新しい版番号を提示し、再同意を求めます。',
          en: 'You may delete your Chronista Hub account and data at any time from the iOS/visionOS app or Web settings (hub.chronista.club/settings). Your shared Creo ID remains preserved for other Chronista apps. Material updates introduce a new Terms version requiring renewed agreement.',
        },
      },
    ],
    contactNote: {
      ja: '規約違反の通報、異議申し立て、その他のお問い合わせは ANYCREATIVE, K.K. お問い合わせ窓口（anycreative.tech/contact）までご連絡ください。',
      en: 'To report a Terms violation, appeal a moderation action, or ask questions about these Terms, contact ANYCREATIVE, K.K. at anycreative.tech/contact.',
    },
  },

  privacy: {
    updatedAt: '2027-01-01',
    summary: {
      ja: 'Chronista Hub（提供元: ANYCREATIVE, K.K.）は、「誰に何を公開するかを常に利用者本人が決められること」を基本原則として設計されています。広告トラッキング SDK や第三者への行動データ販売は一切行わず、認証・在席・Channel 通信に不可欠な最小限のデータのみを取り扱います。',
      en: 'Chronista Hub (published by ANYCREATIVE, K.K.) is built around explicit user-controlled visibility. We embed zero advertising or behavioral tracking SDKs, never sell user data, and process only the minimum data required for authentication, presence, and Channel communication.',
    },
    principles: [
      {
        ja: '第三者広告 SDK・クロスアプリ追跡・行動解析ビーコンの埋め込みゼロ',
        en: 'Zero third-party ad SDKs, zero cross-app tracking, and zero behavioral analytics beacons',
      },
      {
        ja: '在席ステータスと公開玄関（/@handle）の各項目は本人が公開範囲を明示選択でき、いつでもオフに変更可能',
        en: 'Presence visibility and every public front door (/@handle) section are explicitly controlled by you and can be turned off anytime',
      },
      {
        ja: 'すべての通信は TLS 1.3 / QUIC（club-unison）で暗号化され、認証トークンは端末内の保護領域にのみ保存',
        en: 'All network traffic is encrypted via TLS 1.3 / QUIC, and auth tokens remain strictly in device-protected local storage',
      },
    ],
    permissions: [
      {
        id: 'creo-id-auth',
        title: {
          ja: 'Creo ID アカウント認証（OAuth2 + PKCE）',
          en: 'Creo ID Authentication (OAuth2 + PKCE)',
        },
        purpose: {
          ja: '利用者の本人確認、`@handle` および参加 Organization / Channel のメンバーシップ認可のために使用します。',
          en: 'Used to authenticate your account, bind your `@handle`, and authorize Organization and Channel memberships.',
        },
        detail: {
          ja: '認証は `id.creo-memories.in`（OAuth2 Authorization Code + PKCE S256、iOS / visionOS は `ASWebAuthenticationSession` と `tech.anycreative.hub://callback`）で行われ、アプリがパスワードを直接保持することはありません。トークンは iOS / visionOS では Keychain（この端末のみ・バックアップ対象外）、デスクトップではユーザー限定権限の保護ファイル（Unix `0600` / Windows ユーザー限定 DACL）に保存され、ログアウト時に即時削除されます。',
          en: 'Sign-in runs via `id.creo-memories.in` using OAuth2 Authorization Code + PKCE S256 (`ASWebAuthenticationSession` on iOS/visionOS). Chronista Hub never sees or stores your password. Tokens are stored in the Keychain on iOS/visionOS (this-device-only, excluded from backups) and in user-restricted local files on desktop (Unix `0600` / Windows user-only DACL), and are erased immediately upon sign-out.',
        },
      },
      {
        id: 'handle-and-presence',
        title: {
          ja: '`@handle`・在席ステータス・公開玄関（`/@handle`）',
          en: '`@handle`, Presence Status & Public Front Door (`/@handle`)',
        },
        purpose: {
          ja: 'あなたが選択した公開範囲の相手にのみ、現在の在席状態・一言メモ・プロフィール玄関を表示するために使用します。',
          en: 'Used to display your availability, short status note, and front door profile strictly to the audience you select.',
        },
        detail: {
          ja: '在席ステータスは「オフ」「自分のみ」「指定公開（参加グループ限定）」「全体公開」から選択でき、ログアウト時は即座に離席処理されます。未選択の初回ログイン時は、参加中の Organization / Channel があれば「指定公開」、なければ「自分のみ」が初期値として適用され、いつでも変更・オフにできます。公開玄関の在席・公開 Channel・Follow・窓口もトグルごとに非公開へ切り替えられます。',
          en: 'Choose between Off, Only Me, Selected Groups, or Public for presence, and toggle individual front door sections on or off at any time. On initial sign-in without an explicit preference, presence defaults to Selected Groups if you already belong to an Organization or Channel, or Only Me otherwise, and can be changed or turned off immediately. Signing out immediately clears active presence.',
        },
      },
      {
        id: 'channels-and-machines',
        title: {
          ja: 'Channel メッセージおよび登録 Machine メタデータ',
          en: 'Channel Messages & Registered Machine Metadata',
        },
        purpose: {
          ja: '参加メンバー間のメッセージ同期、端末ごとの未読カーソル管理、および登録された Machine ノードの接続状態表示に使用します。',
          en: 'Used to synchronize messages, manage per-device read cursors, and display liveness/lane metadata for registered Machine nodes.',
        },
        detail: {
          ja: '非公開 Channel のメッセージは参加中の active メンバーのみが読み書きできます（Machine 名義の投稿・削除にも、所有アカウントの active membership と所有権検証が必要です）。管理者が公開に設定した公開 Channel のみ、公開玄関や Web から閲覧可能になります。',
          en: 'Private Channel messages are accessible strictly to active members (Machine-authored sends and deletes also require the owning account’s active membership and ownership verification). Only Channels explicitly marked public by an owner/admin are readable publicly.',
        },
      },
      {
        id: 'zero-device-sensors',
        title: {
          ja: '端末センサー・ローカル OS 権限（要求ゼロ）',
          en: 'Device Sensors & Local OS Permissions (None Requested)',
        },
        purpose: {
          ja: 'iOS・iPadOS・visionOS・macOS 版 Chronista Hub は、カメラ・マイク・位置情報・連絡先・写真・Bluetooth・ローカルネットワーク探索の権限を一切要求しません。',
          en: 'Chronista Hub for iOS, iPadOS, visionOS, and macOS requests zero permissions for Camera, Microphone, Location, Contacts, Photos, Bluetooth, or Local Network discovery.',
        },
        detail: {
          ja: 'バックグラウンドでのセンサー取得や LAN スキャンは行わず、Hub サーバー（`hub.chronista.club`）と認証サーバー（`id.creo-memories.in`）への標準暗号化通信（`ITSAppUsesNonExemptEncryption = false`）のみを行います。',
          en: 'The app performs no background sensor capture or LAN scanning, communicating solely with `hub.chronista.club` and `id.creo-memories.in` over standard TLS / QUIC encryption.',
        },
      },
      {
        id: 'processors-and-retention',
        title: {
          ja: '外部委託先・サーバーログ・保持期間',
          en: 'Service Processors, Server Logs & Retention',
        },
        purpose: {
          ja: 'サービスの認証・配信・障害調査・不正利用防止のために外部事業者の基盤と最小限の運用ログを使用します。',
          en: 'We rely on infrastructure processors and minimal operational logs for authentication, delivery, reliability, and abuse investigation.',
        },
        detail: {
          ja: '外部委託先: **Auth0 (Okta)**（`id.creo-memories.in` による Creo ID OAuth2 + PKCE 認証）、**Cloudflare**（`hub.anycreative.tech` ポータルのホスティングおよび observability）、**ANYCREATIVE, K.K. Hub サーバー**（`hub.chronista.club` SurrealDB および運用ログ。障害対応・不正調査のため `handle` / `node_id` / `usr_id` 等を記録）。また運営者が任意で通報通知 Webhook（`HUB_MODERATION_WEBHOOK_URL`）を設定した場合、通報のメタデータ（通報 ID・対象種別 / ID・理由・作成時刻。本文や補足は含めない）を通知先へ送信します。保持期間: 在席ステータスはメモリ上のみで離席・ログアウト時は即消去（切断時は 60 秒の猶予後に消去）、Channel メッセージは削除操作（本文・`target` を即消去し `seq` tombstone のみ保持）または Room / アカウント削除まで保持します。ただし利用者が通報を送信した場合、審査・監査のため通報メタデータ・任意の補足・DB から取得した対象メッセージのスナップショット（`message_snapshot`）を `abuse_report` に保存し、元の Channel メッセージ削除後も監査記録として残ります。`hub_event` 等の運用・イベントログは配信監査・障害調査目的で保持し、定期的な削除またはアカウント削除時に整理します。',
          en: 'Processors: **Auth0 (Okta)** (`id.creo-memories.in` for Creo ID OAuth2 + PKCE authentication), **Cloudflare** (`hub.anycreative.tech` portal hosting and observability), and **ANYCREATIVE, K.K. Hub servers** (`hub.chronista.club` SurrealDB and operational logs recording `handle`, `node_id`, and `usr_id` for reliability and abuse investigation). If an operator configures an optional moderation webhook (`HUB_MODERATION_WEBHOOK_URL`), only report metadata (report ID, target kind/IDs, reason, and timestamp—never message bodies or details) is sent to that endpoint. Retention: presence lives strictly in memory and is cleared immediately on leave/logout (or after a 60s disconnect grace); Channel messages remain until deleted by author/manager (immediately erasing body/target while keeping the `seq` tombstone) or until Room/account deletion. When a user submits an abuse report, report metadata, optional detail, and a DB-verified snapshot of the reported message (`message_snapshot`) are stored in `abuse_report` for moderation review and audit even after the original Channel message is deleted. `hub_event` and operational logs are retained for delivery auditing and troubleshooting and purged periodically or upon account deletion.',
        },
      },
      {
        id: 'account-deletion',
        title: {
          ja: 'データの保持・削除およびお問い合わせ',
          en: 'Data Retention, Account Deletion & Inquiries',
        },
        purpose: {
          ja: '利用者ご自身の判断でいつでも在席情報の停止、投稿の削除、Hub アカウントおよび関連データの削除を実行できます。',
          en: 'You may turn off presence, delete your messages, sign out, or delete your Chronista Hub account and associated Hub data at any time.',
        },
        detail: {
          ja: 'Chronista Hub のアカウントとデータ削除は、iOS / visionOS アプリ内（プロフィールシート / 初回オンボーディングの「アカウント削除」）または Web 設定（hub.chronista.club/settings）から直接実行できます。@handle・プロフィール・Persona・Publication・Activity・Field・Follow・招待・参加情報・個人 Machine・単独の独立 Channel・双方向のユーザーブロック・在席情報を削除し、共有 Channel の過去発言と 1対1窓口は「退会済みユーザー」として匿名化されます。既存の通報レコード（abuse_report）は審査・監査記録として残りますが、退会した利用者の ID（reporter_user / target_user）は「deleted」へ匿名化されます。owner を務める Organization は、他メンバーがいれば最古の admin（いなければ最古の member）へ権限を自動継承し、他にメンバーがいなければ配下データと一緒に削除します。共通の Creo ID 本体は他の Chronista アプリ向けに保持されます（Sign in with Apple の連携解除は iOS 設定、Creo ID 自体の削除や個人データの開示・消去のご依頼は ANYCREATIVE, K.K. お問い合わせ窓口 anycreative.tech/contact）。',
          en: 'You can delete your Chronista Hub account and user data directly inside the iOS / visionOS app (Profile sheet or Onboarding “Delete Account”) or via Web settings (hub.chronista.club/settings). Your @handle, profile, Persona, Publications, Activity, Fields, Follows, invites, memberships, personal Machines, solo independent Channels, bidirectional user blocks, and presence are removed; past messages in shared Channels and direct-contact rooms are anonymized as “Deleted user.” Existing abuse report records (abuse_report) remain for moderation audit, with the deleted user’s IDs (reporter_user / target_user) anonymized as “deleted.” Organizations where you are an owner automatically promote the oldest remaining admin (or member) if others remain, or are deleted together with their resources if you are the sole member. Your shared Creo ID remains active for other Chronista apps. You can revoke Sign in with Apple in iOS Settings, or request full Creo ID deletion and privacy inquiries via ANYCREATIVE, K.K. at anycreative.tech/contact.',
        },
      },
    ],
    contactNote: {
      ja: '本プライバシーポリシーおよび個人データの取り扱い・削除申請に関するお問い合わせは、ANYCREATIVE, K.K. お問い合わせ窓口（anycreative.tech/contact）までご連絡ください。',
      en: 'For any questions regarding this Privacy Policy or account/data deletion requests, please contact ANYCREATIVE, K.K. via anycreative.tech/contact.',
    },
  },

  support: {
    intro: {
      ja: 'Chronista Hub の動作環境、サインイン・公開範囲に関するよくある質問、および公式サポート窓口です。',
      en: 'System requirements, sign-in and visibility FAQs, and official support channels for Chronista Hub.',
    },
    requirements: [
      {
        label: { ja: 'Web ロビー', en: 'Web Lobby' },
        value: {
          ja: 'モダンブラウザ（Safari / Chrome / Edge / Firefox）· https://hub.chronista.club',
          en: 'Modern browsers (Safari / Chrome / Edge / Firefox) · https://hub.chronista.club',
        },
      },
      {
        label: { ja: 'iPhone / iPad / Apple Vision Pro', en: 'iPhone / iPad / Apple Vision Pro' },
        value: {
          ja: 'iOS 17.0 以降 · iPadOS 17.0 以降 · visionOS 2.0 以降（Bundle ID: tech.anycreative.hub）',
          en: 'iOS 17.0+ · iPadOS 17.0+ · visionOS 2.0+ (Bundle ID: tech.anycreative.hub)',
        },
      },
      {
        label: { ja: 'macOS デスクトップ', en: 'macOS Desktop' },
        value: {
          ja: 'Apple Silicon (M1 以降) 搭載 Mac · メニューバー常駐対応',
          en: 'Mac with Apple Silicon (M1 or later) · Menu bar resident support',
        },
      },
      {
        label: { ja: '提供元 / コア仕様', en: 'Publisher / Core' },
        value: {
          ja: 'ANYCREATIVE, K.K. · Rust + club-unison (QUIC) + Creo UI',
          en: 'ANYCREATIVE, K.K. · Rust + club-unison (QUIC) + Creo UI',
        },
      },
    ],
    faqs: [
      {
        q: {
          ja: 'Web ロビー（hub.chronista.club）とアプリ版（iOS / visionOS / Mac）はどう使い分けますか？',
          en: 'How do the Web Lobby (hub.chronista.club) and the native Apple / Mac apps relate?',
        },
        a: {
          ja: 'どちらも同じ Creo ID と単一の Unison プロトコルでつながっています。外出先や初めての参加、公開玄関（/@handle）の編集はブラウザの Web ロビーから即座に行え、日常の常駐在席やモバイル・空間ウインドウでの快適な会話には iPhone / iPad / Apple Vision Pro / Mac アプリ版を利用できます。',
          en: 'All surfaces share your Creo ID and connect over the same Unison protocol. Use the Web Lobby for instant zero-install access and Front Door editing, and use the iPhone, iPad, Apple Vision Pro, or Mac menu bar apps for everyday presence and spatial/mobile messaging.',
        },
      },
      {
        q: {
          ja: '自分の在席ステータスや一言が「誰に見えているか」を確認する方法はありますか？',
          en: 'How can I verify who is able to see my current presence status?',
        },
        a: {
          ja: '画面右上の `@handle` ステータスピルをタップ（クリック）すると開くプロフィールシート下部に「公開見え方サマリ」が常時表示されます。現在の公開範囲（オフ・自分のみ・指定公開のグループ数・全体公開）と、公開玄関 `/@handle` 側の在席トグル状態がひと目で確認できます。',
          en: 'Open your `@handle` status pill in the top bar. The Visibility Summary at the bottom of your profile card shows your active scope (Off, Only Me, Selected Groups count, or Public) alongside your `/@handle` front door presence toggle.',
        },
      },
      {
        q: {
          ja: 'サインイン時に別のアカウントへ切り替えたい、またはサインインが完了しない場合は？',
          en: 'How do I switch Creo ID accounts or recover if sign-in is interrupted?',
        },
        a: {
          ja: 'メニュー（⋯）から「ログアウト」を実行するか、初回 `@handle` 設定画面の「別のアカウントでやり直す」を押すと、次回のサインイン時にアカウント選択画面が強制表示されます。サインイン途中でブラウザを閉じた場合も「キャンセル」で即座に初期画面へ戻れます。',
          en: 'Choose "Log Out" from the top-right `⋯` menu (or "Start over with another account" during handle onboarding) to prompt fresh account selection on next sign-in. You can also cancel an in-progress login at any time.',
        },
      },
      {
        q: {
          ja: 'アカウントや Hub 上のデータの削除をお願いしたい場合はどこから連絡できますか？',
          en: 'How can I request deletion of my account and Hub data?',
        },
        a: {
          ja: 'iOS / visionOS アプリ内（プロフィールシート / 初回オンボーディング）または Web 設定（hub.chronista.club/settings）から、共通の Creo ID を残したまま Chronista Hub のアカウントとデータを直接削除できます。Creo ID 自体の削除をご希望の場合は、ANYCREATIVE, K.K. お問い合わせ窓口（anycreative.tech/contact）よりご連絡ください。',
          en: 'You can delete your Chronista Hub account and data directly inside the iOS / visionOS app (Profile sheet or Onboarding) or via Web settings (hub.chronista.club/settings) while keeping your shared Creo ID. To request full Creo ID deletion, contact ANYCREATIVE, K.K. Support at anycreative.tech/contact.',
        },
      },
    ],
  },
}
