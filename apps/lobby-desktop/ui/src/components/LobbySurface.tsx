import {
  createEffect,
  createMemo,
  createSignal,
  createUniqueId,
  flush,
  For,
  onCleanup,
  onSettled,
  Show,
} from "solid-js";
import type {
  ActiveRoom,
  FieldEntry,
  FieldRecord,
  HumanEntry,
  Invite,
  LobbyBridge,
  LobbyHostState,
  Organization,
  Room,
  RoomMessage,
  Visibility,
  MachineEntry,
} from "../bridge";
import {
  atHandle,
  avatarInitials,
  humanIdentity,
  humanIdentityLabel,
  canManageField,
  canManageOrg,
  DEFAULT_PRODUCTION_UNISON_ENDPOINT,
  defaultPresenceGroups,
  describeHeaderStatusPill,
  describeHubError,
  describePresenceExposure,
  enrolledMachineHandles,
  enrolledMachineLabel,
  errorContextFor,
  fieldSlugPlaceholder,
  generateHandlePhrase,
  inviteeLabel,
  inviteLabel,
  isStrictCanonicalHandle,
  isValidCanonicalHandle,
  knownHandleForUser,
  memberLabel,
  normalizeFieldSlug,
  normalizeHandleDraft,
  resolveMachineInspector,
  resolveMessageTarget,
  senderLabel,
} from "../bridge";
import {
  applyDocumentTheme,
  normalizeTheme,
  observeSystemLightMode,
  resolveEffectiveTheme,
  systemPrefersLight,
} from "../theme";
import { ThemeMenu } from "./ThemeMenu";

export interface LobbySurfaceProps {
  bridge: LobbyBridge;
  class?: string;
  /** When true, applies theme only on `.lobby-surface` instead of `document.documentElement`. */
  embedded?: boolean;
}

type DoorMode = "off" | Visibility;

type TopOverlay =
  | { kind: "none" }
  | { kind: "hubMenu" }
  | { kind: "selfProfile" }
  | { kind: "otherProfile"; entry: HumanEntry };

/** `assets/brand/source.svg` と完全一致する案 M3 Metaball Tetrahedron のフレームパス（256 viewBox）。 */
const HUB_METABALL_PATH =
  "M106.2 9.1C103.5 9.6 99.9 10.6 97.2 12.0C94.5 13.3 92.0 15.1 89.9 17.4C87.8 19.6 85.8 22.5 84.5 25.5C83.2 28.5 82.3 32.0 82.2 35.5C82.1 39.0 82.9 43.2 83.9 46.4C84.9 49.6 87.1 51.5 88.3 54.6C89.5 57.6 91.0 61.4 90.8 64.5C90.7 67.6 88.5 70.3 87.2 73.2C85.9 76.1 84.5 78.9 83.1 81.8C81.7 84.6 80.4 87.4 79.0 90.2C77.7 93.1 76.2 96.2 74.8 99.0C73.5 101.8 72.3 104.4 70.9 107.3C69.5 110.1 68.2 113.6 66.6 116.2C64.9 118.8 63.7 121.6 60.9 123.0C58.2 124.5 53.4 124.1 50.0 125.0C46.7 125.8 43.7 126.6 41.0 128.1C38.2 129.6 35.7 131.7 33.7 133.9C31.7 136.2 30.0 138.5 28.8 141.6C27.7 144.7 26.6 148.9 26.6 152.5C26.6 156.1 27.7 160.3 28.9 163.4C30.0 166.4 31.7 168.7 33.7 171.0C35.7 173.2 38.2 175.3 41.0 176.8C43.7 178.2 46.6 179.5 50.0 179.9C53.5 180.3 58.4 180.0 61.8 179.2C65.3 178.5 67.7 176.4 70.8 175.1C73.8 173.9 76.9 171.9 79.9 172.0C83.0 172.1 86.1 174.3 89.0 175.6C91.9 176.9 94.4 178.4 97.2 179.8C99.9 181.2 103.1 182.5 105.7 184.2C108.2 185.9 111.2 187.2 112.6 190.1C114.0 192.9 113.4 197.9 114.1 201.4C114.8 205.0 115.6 208.5 116.9 211.4C118.1 214.3 119.7 216.5 121.7 218.7C123.7 220.8 126.2 222.9 128.9 224.4C131.6 225.9 134.5 227.3 138.0 227.8C141.5 228.4 146.4 228.4 149.9 227.7C153.4 227.1 156.4 225.7 159.1 224.1C161.8 222.5 164.1 220.6 166.1 218.3C168.1 216.0 169.8 213.5 171.1 210.5C172.3 207.5 173.3 204.0 173.5 200.5C173.7 197.1 173.0 193.0 172.2 189.7C171.3 186.3 168.8 183.8 168.4 180.6C167.9 177.4 168.3 173.5 169.3 170.6C170.3 167.7 172.5 165.8 174.2 163.3C176.0 160.8 177.5 157.8 179.7 155.7C181.8 153.6 183.8 151.6 187.1 150.7C190.4 149.8 196.0 150.9 199.6 150.3C203.3 149.7 206.4 148.5 209.1 147.0C211.8 145.5 214.0 143.6 215.9 141.3C217.9 139.0 219.5 136.7 220.5 133.4C221.6 130.2 222.3 125.3 222.0 121.7C221.8 118.0 220.4 114.5 218.9 111.7C217.5 108.8 215.4 106.5 213.2 104.5C211.0 102.6 208.7 101.0 205.6 99.9C202.6 98.8 198.7 98.1 195.1 98.0C191.5 98.0 187.5 99.9 184.2 99.6C180.9 99.4 177.7 97.9 175.1 96.3C172.5 94.6 170.9 92.0 168.7 89.9C166.6 87.8 164.6 85.7 162.5 83.5C160.3 81.4 158.2 79.2 156.1 77.0C154.0 74.9 151.9 72.7 149.8 70.6C147.6 68.4 145.5 66.3 143.4 64.1C141.3 61.9 138.5 60.2 137.3 57.3C136.1 54.4 136.1 50.4 136.2 46.7C136.2 43.1 137.9 39.1 137.7 35.5C137.6 31.9 136.5 28.2 135.3 25.2C134.0 22.2 132.1 19.6 130.0 17.4C127.9 15.2 125.4 13.3 122.7 11.9C119.9 10.6 116.2 9.6 113.5 9.1C110.8 8.6 109.0 8.6 106.2 9.1Z " +
  "M124.4 63.3C123.6 63.7 122.3 64.5 121.7 65.4C121.1 66.4 120.9 67.7 120.8 69.1C120.8 70.4 121.1 72.2 121.2 73.6C121.4 75.0 121.6 76.0 121.8 77.2C122.1 78.5 122.3 79.8 122.6 81.1C122.8 82.3 123.0 83.3 123.5 84.5C123.9 85.6 124.5 87.0 125.3 87.9C126.0 88.8 127.1 89.4 128.0 89.9C128.9 90.4 129.7 90.6 130.7 90.9C131.8 91.2 133.1 91.6 134.3 91.9C135.6 92.2 136.8 92.6 138.0 93.0C139.2 93.4 140.5 94.0 141.6 94.4C142.7 94.9 143.4 95.3 144.3 95.8C145.2 96.4 146.1 96.9 147.0 97.6C147.9 98.2 148.9 98.9 149.8 99.6C150.6 100.3 151.3 101.0 152.1 101.7C152.8 102.5 153.6 103.3 154.3 104.1C155.0 104.9 155.5 105.6 156.1 106.5C156.7 107.3 157.3 108.3 157.9 109.3C158.5 110.3 159.2 111.6 159.7 112.6C160.3 113.6 160.7 114.5 161.3 115.3C161.9 116.2 162.4 117.2 163.4 117.7C164.3 118.2 165.9 118.6 167.0 118.4C168.0 118.1 169.0 117.0 169.6 116.2C170.3 115.4 170.6 114.7 170.9 113.5C171.2 112.3 171.6 110.3 171.4 109.0C171.2 107.6 170.5 106.4 169.9 105.3C169.3 104.3 168.5 103.5 167.9 102.7C167.3 102.0 166.8 101.5 166.1 100.7C165.4 100.0 164.3 98.9 163.5 98.1C162.8 97.3 162.3 96.8 161.5 96.0C160.8 95.3 159.9 94.3 159.1 93.5C158.3 92.8 157.8 92.2 157.0 91.4C156.3 90.7 155.4 89.8 154.7 89.0C153.9 88.2 153.2 87.5 152.5 86.8C151.7 86.0 151.0 85.3 150.2 84.5C149.5 83.7 148.7 82.9 147.9 82.1C147.2 81.4 146.6 80.7 145.8 79.9C145.0 79.2 144.2 78.3 143.4 77.5C142.7 76.8 142.1 76.2 141.3 75.4C140.6 74.6 139.6 73.6 138.9 72.9C138.1 72.1 137.7 71.6 136.9 70.9C136.1 70.1 135.1 69.1 134.3 68.3C133.6 67.5 133.0 67.0 132.2 66.3C131.5 65.7 130.8 65.0 129.8 64.5C128.8 63.9 127.1 63.3 126.2 63.1C125.3 62.9 125.1 62.9 124.4 63.3Z " +
  "M105.3 66.3C104.8 66.5 103.2 66.7 102.3 67.3C101.4 67.8 100.6 68.7 99.9 69.6C99.2 70.5 98.6 71.5 98.1 72.5C97.5 73.5 97.0 74.5 96.6 75.4C96.1 76.4 95.8 77.1 95.3 78.1C94.8 79.2 94.1 80.7 93.5 81.7C93.0 82.8 92.7 83.5 92.2 84.5C91.8 85.4 91.3 86.3 90.8 87.4C90.3 88.5 89.7 89.8 89.2 90.8C88.7 91.9 88.4 92.5 87.9 93.5C87.4 94.6 86.8 95.8 86.3 96.9C85.8 97.9 85.3 98.9 84.8 99.9C84.4 100.9 84.0 101.6 83.5 102.6C83.0 103.7 82.3 105.2 81.8 106.2C81.3 107.3 81.0 108.0 80.5 109.0C80.0 109.9 79.5 110.9 79.0 112.0C78.5 113.0 77.9 114.3 77.5 115.3C77.0 116.3 76.6 117.0 76.2 118.0C75.7 119.1 75.0 120.6 74.5 121.7C74.1 122.7 73.8 123.2 73.6 124.4C73.4 125.6 73.2 127.7 73.4 128.9C73.5 130.1 73.9 130.7 74.5 131.6C75.1 132.5 75.9 133.6 76.8 134.3C77.6 135.1 78.4 135.8 79.5 136.2C80.6 136.5 82.4 136.5 83.6 136.2C84.7 136.0 85.5 135.5 86.3 134.7C87.0 134.0 87.7 132.8 88.1 131.7C88.5 130.6 88.6 129.2 88.8 128.0C88.9 126.8 89.0 125.7 89.2 124.4C89.3 123.0 89.6 121.1 89.9 119.8C90.2 118.5 90.5 117.6 90.8 116.5C91.2 115.5 91.5 114.5 92.0 113.5C92.4 112.4 93.0 111.3 93.5 110.2C94.1 109.2 94.8 108.2 95.4 107.3C96.0 106.4 96.6 105.6 97.2 104.8C97.8 104.0 98.3 103.4 99.1 102.6C99.8 101.8 100.9 100.8 101.7 100.1C102.6 99.3 103.4 98.7 104.2 98.1C105.1 97.4 105.9 96.9 106.8 96.3C107.6 95.7 108.5 95.1 109.3 94.5C110.1 93.8 111.0 93.2 111.7 92.3C112.3 91.3 113.0 90.2 113.3 89.0C113.6 87.9 113.5 86.6 113.5 85.4C113.5 84.2 113.2 83.0 113.1 81.8C112.9 80.6 112.7 79.4 112.5 78.1C112.2 76.8 112.0 75.3 111.7 74.1C111.4 72.8 111.2 71.9 110.8 70.9C110.3 69.8 109.9 68.6 109.0 67.9C108.1 67.1 106.0 66.6 105.4 66.3C104.8 66.1 105.8 66.2 105.3 66.3Z " +
  "M166.1 133.3C165.0 133.4 164.1 134.5 163.4 135.3C162.7 136.0 162.4 137.0 161.9 138.0C161.5 138.9 161.1 140.0 160.6 141.1C160.2 142.2 159.7 143.3 159.2 144.3C158.7 145.3 158.3 146.1 157.7 147.0C157.2 147.9 156.6 148.9 155.9 149.8C155.3 150.7 154.5 151.7 153.7 152.5C153.0 153.3 152.4 154.0 151.6 154.7C150.8 155.5 149.8 156.3 149.0 157.0C148.2 157.7 147.6 158.1 146.8 158.8C146.0 159.5 144.9 160.4 144.3 161.3C143.7 162.2 143.1 163.3 143.2 164.3C143.2 165.2 143.8 166.3 144.6 167.0C145.4 167.7 146.8 168.2 147.9 168.6C149.1 168.9 150.2 169.1 151.6 169.2C152.9 169.3 154.9 169.2 156.1 169.0C157.3 168.7 158.0 168.1 158.8 167.5C159.7 166.9 160.4 166.0 161.2 165.2C161.9 164.3 162.7 163.3 163.3 162.5C164.0 161.6 164.6 160.7 165.2 159.9C165.8 159.0 166.4 158.2 167.0 157.3C167.6 156.4 168.2 155.6 168.8 154.7C169.4 153.8 170.0 153.0 170.6 152.1C171.2 151.1 171.9 150.1 172.4 149.2C173.0 148.2 173.5 147.2 173.8 146.1C174.1 145.1 174.3 143.9 174.2 142.8C174.2 141.7 173.8 140.5 173.3 139.4C172.9 138.3 172.2 137.0 171.6 136.2C171.0 135.3 170.6 134.6 169.7 134.1C168.8 133.6 167.1 133.1 166.1 133.3Z " +
  "M89.0 147.0C88.0 147.1 87.2 147.4 86.3 148.0C85.4 148.6 84.4 149.6 83.8 150.7C83.3 151.7 83.1 152.9 83.0 154.3C82.9 155.7 83.0 157.6 83.3 158.8C83.6 160.0 84.2 160.7 84.8 161.5C85.4 162.4 86.3 163.1 87.2 163.7C88.1 164.3 89.0 164.9 89.9 165.4C90.9 166.0 91.8 166.4 92.8 167.0C93.9 167.5 95.2 168.2 96.3 168.8C97.3 169.3 98.1 169.7 99.0 170.2C99.9 170.6 100.7 171.0 101.7 171.6C102.7 172.1 104.1 172.8 105.1 173.3C106.2 173.9 107.1 174.4 108.1 174.8C109.0 175.3 109.7 175.7 110.8 176.2C111.8 176.6 113.2 177.3 114.4 177.6C115.6 178.0 116.8 178.3 118.0 178.2C119.2 178.1 120.6 177.6 121.7 177.1C122.7 176.6 123.5 176.0 124.4 175.3C125.2 174.7 125.9 174.1 126.6 173.3C127.2 172.5 128.2 171.7 128.3 170.6C128.4 169.6 127.8 167.8 127.2 167.0C126.5 166.1 125.4 165.9 124.4 165.6C123.3 165.2 122.0 165.0 120.7 164.7C119.5 164.4 118.3 164.2 117.1 163.9C115.9 163.6 114.6 163.2 113.5 162.8C112.4 162.4 111.5 162.0 110.4 161.5C109.3 161.0 108.1 160.4 107.1 159.8C106.2 159.3 105.3 158.7 104.4 158.1C103.6 157.4 102.7 156.7 101.9 156.1C101.2 155.5 100.7 155.0 99.9 154.2C99.1 153.5 98.1 152.3 97.3 151.6C96.5 150.8 96.1 150.3 95.4 149.6C94.6 148.9 93.7 148.0 92.6 147.6C91.6 147.1 90.1 146.9 89.0 147.0Z";

function HubBrandIcon(props: { size?: "header" | "hero" }) {
  const gradId = `hub-core-${createUniqueId()}`;
  const isHero = () => props.size === "hero";
  return (
    <span
      class={isHero() ? "lobby-brand-icon lobby-brand-icon-hero" : "lobby-brand-icon"}
      role="img"
      aria-label="Chronista Hub"
      data-testid={isHero() ? "hub-brand-hero" : "hub-brand-icon"}
    >
      <svg
        class="lobby-brand-svg"
        viewBox="10 4 228 228"
        aria-hidden="true"
      >
        <defs>
          <linearGradient id={gradId} x1="20%" y1="15%" x2="80%" y2="85%">
            <stop offset="0%" stop-color="#f5da7b" />
            <stop offset="100%" stop-color="#dfa937" />
          </linearGradient>
        </defs>
        <line
          x1="54.4"
          y1="152.4"
          x2="195.9"
          y2="124.3"
          stroke="#8fd4b8"
          stroke-width="6"
          stroke-opacity="0.34"
          stroke-linecap="round"
        />
        <line
          x1="109.9"
          y1="36.7"
          x2="143.8"
          y2="198.6"
          stroke="#8fd4b8"
          stroke-width="6"
          stroke-opacity="0.5"
          stroke-linecap="round"
        />
        <path d={HUB_METABALL_PATH} fill="currentColor" fill-rule="evenodd" />
        <circle cx="126" cy="128" r="27" fill={`url(#${gradId})`} />
        <circle cx="109.9" cy="36.7" r="19" fill="#f98f3a" />
        <circle cx="54.4" cy="152.4" r="19" fill="#54aad1" />
        <circle cx="195.9" cy="124.3" r="17.5" fill="#509a8f" />
        <circle cx="143.8" cy="198.6" r="21" fill="#66ac69" />
      </svg>
    </span>
  );
}

type SectionIconKind =
  | "people"
  | "machines"
  | "fields"
  | "channels"
  | "organizations";

function SectionIcon(props: { kind: SectionIconKind }) {
  return (
    <svg
      class="lobby-section-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      data-section-icon={props.kind}
    >
      <Show when={props.kind === "people"}>
        <path d="M15.5 20v-1.5a3.8 3.8 0 0 0-3.8-3.8H6.3a3.8 3.8 0 0 0-3.8 3.8V20" />
        <circle cx="9" cy="7.5" r="3.2" />
        <path d="M21.5 20v-1.4a3.5 3.5 0 0 0-2.7-3.4" />
        <path d="M15.5 4.4a3.2 3.2 0 0 1 0 6.2" />
      </Show>
      <Show when={props.kind === "machines"}>
        <rect x="5.5" y="5.5" width="13" height="13" rx="2" />
        <rect x="9.5" y="9.5" width="5" height="5" rx="0.8" />
        <path d="M9.5 3v2.5M14.5 3v2.5M9.5 18.5V21M14.5 18.5V21M3 9.5h2.5M3 14.5h2.5M18.5 9.5H21M18.5 14.5H21" />
      </Show>
      <Show when={props.kind === "fields"}>
        <path d="M12 3.2 19.8 7.6v8.8L12 20.8 4.2 16.4V7.6L12 3.2z" />
        <path d="M4.2 7.6 12 12l7.8-4.4" />
        <path d="M12 12v8.8" />
      </Show>
      <Show when={props.kind === "channels"}>
        <path d="M20 14.5a2 2 0 0 1-2 2H8.2L4 20V5.5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2z" />
      </Show>
      <Show when={props.kind === "organizations"}>
        <circle cx="12" cy="12" r="9" />
        <circle cx="9.6" cy="10" r="2.1" />
        <circle cx="14.8" cy="10.4" r="1.8" />
        <path d="M6.4 16.5a3.5 3.5 0 0 1 6.4 0" />
        <path d="M13 16.5a2.8 2.8 0 0 1 4.6-.2" />
      </Show>
    </svg>
  );
}

function describeRingDotA11y(
  liveness: "connected" | "grace" | "offline" | "off",
  visibility: Visibility | null,
): string {
  const liveLabel =
    liveness === "connected"
      ? "接続中"
      : liveness === "grace"
        ? "猶予中"
        : liveness === "off"
          ? "在席オフ"
          : "待機中";
  const visLabel =
    visibility === "public"
      ? "全体公開"
      : visibility === "shared"
        ? "指定公開"
        : visibility === "private"
          ? "自分のみ"
          : "オフ";
  return `${liveLabel}・${visLabel}`;
}

/** 2 軸在席ドット（中心＝接続状態、外周リング＝公開範囲 off / private / shared / public）。 */
function PresenceRingDot(props: {
  liveness: "connected" | "grace" | "offline" | "off" | undefined;
  visibility?: Visibility | null;
  title?: string;
  exposeA11y?: boolean;
}) {
  const vis = () => props.visibility ?? null;
  const live = () => (vis() === null ? "off" : (props.liveness ?? "offline"));
  return (
    <span
      class="presence-dot presence-ring-dot"
      data-liveness={live()}
      data-visibility={vis() ?? "off"}
      title={props.title}
      role={props.exposeA11y ? "img" : undefined}
      aria-label={
        props.exposeA11y ? describeRingDotA11y(live(), vis()) : undefined
      }
      aria-hidden={props.exposeA11y ? undefined : "true"}
    >
      <svg class="presence-ring-svg" viewBox="0 0 20 20" aria-hidden="true">
        <circle class="presence-ring-outer" cx="10" cy="10" r="8" fill="none" />
        <Show when={vis() !== null}>
          <circle class="presence-ring-center" cx="10" cy="10" r="4.3" />
        </Show>
      </svg>
    </span>
  );
}

export function LobbySurface(props: LobbySurfaceProps) {
  const [hostState, setHostState] = createSignal<LobbyHostState>(
    props.bridge.getState(),
  );
  const [notice, setNotice] = createSignal<{
    tone: "info" | "error";
    text: string;
  } | null>(null);

  // Profile / onboarding handle claim drafts
  const [handleDraft, setHandleDraft] = createSignal("");
  const [suggestedHandle, setSuggestedHandle] = createSignal(
    generateHandlePhrase(),
  );
  const [onboardingDisplayNameDraft, setOnboardingDisplayNameDraft] =
    createSignal("");
  const [isClaimingHandle, setIsClaimingHandle] = createSignal(false);
  const [termsAcceptedDraft, setTermsAcceptedDraft] = createSignal(false);
  const [isAcceptingTerms, setIsAcceptingTerms] = createSignal(false);
  const [isLoggingOut, setIsLoggingOut] = createSignal(false);
  const [editingDisplayName, setEditingDisplayName] = createSignal(false);
  const [displayNameDraft, setDisplayNameDraft] = createSignal("");

  // UGC moderation (STORE-2 / Guideline 1.2)
  const [hiddenReportedMsgIds, setHiddenReportedMsgIds] = createSignal<
    Set<string>
  >(new Set());
  const [reportTarget, setReportTarget] = createSignal<
    | { kind: "message"; roomId: string; msgId: string; senderLabel: string; senderUsrId: string | null }
    | { kind: "user"; usrId: string; label: string }
    | null
  >(null);
  const [reportReason, setReportReason] = createSignal<
    "spam" | "harassment" | "hate_speech" | "inappropriate" | "illegal" | "other"
  >("inappropriate");
  const [reportDetail, setReportDetail] = createSignal("");
  const [isSubmittingReport, setIsSubmittingReport] = createSignal(false);
  const [postReportBlockCandidate, setPostReportBlockCandidate] = createSignal<{
    usrId: string;
    label: string;
  } | null>(null);

  // Door / presence & unified profile popover drafts
  const [statusDraft, setStatusDraft] = createSignal("");
  const [statusEdited, setStatusEdited] = createSignal(false);
  const [sharedGroups, setSharedGroups] = createSignal<string[]>([]);
  const [doorPickerMode, setDoorPickerMode] = createSignal<DoorMode | null>(
    null,
  );
  const [topOverlay, setTopOverlay] = createSignal<TopOverlay>({
    kind: "none",
  });
  const showHubMenu = createMemo(() => topOverlay().kind === "hubMenu");
  const showSelfProfile = createMemo(() => topOverlay().kind === "selfProfile");
  const activeOtherProfile = createMemo<HumanEntry | null>(() => {
    const cur = topOverlay();
    return cur.kind === "otherProfile" ? cur.entry : null;
  });
  let surfaceRef: HTMLDivElement | undefined;
  let statusPillTriggerRef: HTMLButtonElement | undefined;
  let profilePopoverRef: HTMLDivElement | undefined;
  let lastProfileTriggerEl: HTMLElement | null = null;
  let lastProfileTriggerTestId: string | null = null;
  let hubMenuWrapRef: HTMLDivElement | undefined;
  let hubMenuTriggerRef: HTMLButtonElement | undefined;

  const measureCompactSurface = (): boolean => {
    const w =
      surfaceRef && surfaceRef.clientWidth > 0
        ? surfaceRef.clientWidth
        : typeof window !== "undefined" && window.innerWidth > 0
          ? window.innerWidth
          : 1024;
    return w <= 680;
  };
  const [isCompactSurface, setIsCompactSurface] = createSignal(
    measureCompactSurface(),
  );

  const closeProfilePopover = (restoreFocus = false) => {
    const wasSelf = showSelfProfile();
    const otherId = activeOtherProfile()?.id ?? null;
    const wasOpen = wasSelf || otherId !== null;
    if (!wasOpen) return;
    const savedTriggerEl = lastProfileTriggerEl;
    const savedTriggerTestId = lastProfileTriggerTestId;
    lastProfileTriggerEl = null;
    lastProfileTriggerTestId = null;
    if (topOverlay().kind === "selfProfile" || topOverlay().kind === "otherProfile") {
      setTopOverlay({ kind: "none" });
    }
    setEditingDisplayName(false);
    if (restoreFocus) {
      // Flush reactive updates so compact-sheet background `inert` is removed before focusing trigger
      flush();
      const resolveAndFocus = () => {
        const target =
          savedTriggerEl && savedTriggerEl.isConnected
            ? savedTriggerEl
            : (savedTriggerTestId
                ? document.querySelector<HTMLElement>(
                    `[data-testid="${savedTriggerTestId}"]`,
                  )
                : null) ??
              (otherId
                ? document.querySelector<HTMLElement>(
                    `[data-testid="human-${otherId}"]`,
                  )
                : null) ??
              statusPillTriggerRef;
        target?.focus();
      };
      resolveAndFocus();
      queueMicrotask(resolveAndFocus);
    }
  };

  // Places creation drafts
  const [showNewOrg, setShowNewOrg] = createSignal(false);
  const [orgHandleDraft, setOrgHandleDraft] = createSignal("");
  const [orgNameDraft, setOrgNameDraft] = createSignal("");
  const [activeOrgManage, setActiveOrgManage] = createSignal<string | null>(
    null,
  );
  const [orgInviteUserDraft, setOrgInviteUserDraft] = createSignal("");

  const [showNewRoom, setShowNewRoom] = createSignal(false);
  const [roomNameDraft, setRoomNameDraft] = createSignal("");
  const [roomOrgDraft, setRoomOrgDraft] = createSignal("");

  const [showNewField, setShowNewField] = createSignal(false);
  const [fieldTitleDraft, setFieldTitleDraft] = createSignal("");
  const [fieldSlugDraft, setFieldSlugDraft] = createSignal("");
  const [fieldOwnerDraft, setFieldOwnerDraft] = createSignal("");
  const [fieldVisibilityDraft, setFieldVisibilityDraft] =
    createSignal<Visibility>("private");
  const [fieldRoomDraft, setFieldRoomDraft] = createSignal("");

  // Active room conversation & drawer drafts (per-room drafts + double-send guard)
  const [messageDraft, setMessageDraft] = createSignal("");
  const [roomDrafts, setRoomDrafts] = createSignal<Record<string, string>>({});
  const [sendingRooms, setSendingRooms] = createSignal<Set<string>>(new Set());
  const sendingRoomsSync = new Set<string>();
  let lastDraftRoomId = "";
  let authSessionGen = 0;
  let markReadRetryTimer: ReturnType<typeof setTimeout> | null = null;
  let markReadRetryDelayMs = 1500;
  const [markReadRetryTick, setMarkReadRetryTick] = createSignal(0);
  const [windowVisible, setWindowVisible] = createSignal(
    typeof document === "undefined" || document.visibilityState !== "hidden",
  );
  const [targetAgentMachine, setTargetAgentMachine] = createSignal(false);
  const [selectedMachineHandle, setSelectedMachineHandle] = createSignal<
    string | null
  >(null);
  const [customTargetDraft, setCustomTargetDraft] = createSignal("");
  const [showCustomTarget, setShowCustomTarget] = createSignal(false);
  const [showRoomDrawer, setShowRoomDrawer] = createSignal(false);
  const [roomInviteDraft, setRoomInviteDraft] = createSignal("");
  const [machineNodeDraft, setMachineNodeDraft] = createSignal("");
  const [activeMachineId, setActiveMachineId] = createSignal<string | null>(
    null,
  );
  const [machineEnrollRoomDraft, setMachineEnrollRoomDraft] = createSignal("");
  const [copiedToken, setCopiedToken] = createSignal<string | null>(null);

  // Subscribe to bridge pushes
  const unsub = props.bridge.subscribe((push) => {
    if (push.kind === "state") {
      setHostState(push.state);
      // 抜けた・外された Org の管理カードは閉じる（iOS の HubStore と同じ）。
      const managed = activeOrgManage();
      if (
        managed &&
        !push.state.snapshot.orgs.some((o) => o.handle === managed)
      ) {
        setActiveOrgManage(null);
        setOrgInviteUserDraft("");
      }
    } else if (push.kind === "event") {
      const ev = push.event;
      if (ev.type === "roomRevoked") {
        setShowRoomDrawer(false);
        setNotice({
          tone: "info",
          text: `Channel (${ev.roomId}) へのアクセスが終了しました。`,
        });
      } else if (ev.type === "authenticationFailed") {
        setNotice({
          tone: "error",
          text: `認証エラー: ${describeHubError(ev.message, "general")}`,
        });
      } else if (ev.type === "error") {
        setNotice({ tone: "error", text: describeHubError(ev.message, "general") });
      }
    } else if (push.kind === "commandResult" && !push.ok && push.error) {
      const isStaleOnboardingError =
        (push.cmd === "claimInitialHandle" ||
          push.cmd === "updateDisplayName") &&
        (logoutInFlight || hostState().auth.status !== "loggedIn");
      if (!isStaleOnboardingError && push.cmd !== "markRead") {
        setNotice({
          tone: "error",
          text: describeHubError(push.error, errorContextFor(push.cmd)),
        });
      }
    }
  });
  onCleanup(unsub);

  /** Persisted `{family}-{mode}` (mode may be `system`). */
  const theme = createMemo(() => normalizeTheme(hostState().theme));
  /** OS appearance, tracked live so `system` follows light/dark switches. */
  const [prefersLight, setPrefersLight] = createSignal(systemPrefersLight());
  onSettled(() => observeSystemLightMode(setPrefersLight));
  /** Concrete Creo UI theme (`{family}-{light|dark}`) for `data-theme`. */
  const resolvedTheme = createMemo(() =>
    resolveEffectiveTheme(theme(), prefersLight()),
  );
  createEffect(
    () => ({ t: theme(), light: prefersLight(), embedded: Boolean(props.embedded) }),
    ({ t, light, embedded }) => {
      if (!embedded) {
        applyDocumentTheme(t, light);
      }
    },
  );

  const snapshot = createMemo(() => hostState().snapshot);
  const me = createMemo(() => snapshot().me);
  const myPresence = createMemo(() => snapshot().myPresence);
  const activeRoom = createMemo<ActiveRoom | null>(
    () => snapshot().activeRoom,
  );
  const validGroupIds = createMemo(
    () =>
      new Set<string>([
        ...snapshot().orgs.map((o) => o.usrId),
        ...snapshot().rooms.map((r) => r.roomId),
      ]),
  );

  // Track last sent markRead per room to avoid duplicate commands
  let lastMarkedRoom = "";
  let lastMarkedSeq = 0;
  // Invalidates in-flight onboarding claims when leaving the loggedIn state
  let claimSessionGen = 0;
  // Synchronous double-submit guard (SolidJS 2 may defer signal reads until flush)
  let claimInFlight = false;
  let logoutInFlight = false;

  const isProfileOpen = createMemo(
    () => showSelfProfile() || activeOtherProfile() !== null,
  );
  const isModalProfileSheet = createMemo(
    () => isProfileOpen() && isCompactSurface(),
  );

  onSettled(() => {
    const syncCompact = () => setIsCompactSurface(measureCompactSurface());
    syncCompact();
    let resizeObs: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined" && surfaceRef) {
      resizeObs = new ResizeObserver(syncCompact);
      resizeObs.observe(surfaceRef);
    }
    window.addEventListener("resize", syncCompact);

    const onPointer = (ev: Event) => {
      const target = ev.target as Node | null;
      if (
        showHubMenu() &&
        hubMenuWrapRef &&
        !hubMenuWrapRef.contains(target)
      ) {
        setTopOverlay({ kind: "none" });
      }
      if (
        (showSelfProfile() || activeOtherProfile() !== null) &&
        profilePopoverRef &&
        !profilePopoverRef.contains(target) &&
        (!statusPillTriggerRef || !statusPillTriggerRef.contains(target))
      ) {
        closeProfilePopover(false);
      }
    };
    const onKey = (ev: KeyboardEvent) => {
      if (ev.isComposing || ev.keyCode === 229) return;
      if (
        ev.key === "Tab" &&
        isModalProfileSheet() &&
        profilePopoverRef
      ) {
        const active = document.activeElement as HTMLElement | null;
        if (
          surfaceRef &&
          active &&
          active !== document.body &&
          !surfaceRef.contains(active)
        ) {
          return;
        }
        const focusables = [
          ...profilePopoverRef.querySelectorAll<HTMLElement>(
            'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
          ),
        ];
        if (focusables.length === 0) {
          ev.preventDefault();
          profilePopoverRef.focus();
          return;
        }
        const first = focusables[0]!;
        const last = focusables[focusables.length - 1]!;
        if (ev.shiftKey) {
          if (!active || !profilePopoverRef.contains(active) || active === first) {
            ev.preventDefault();
            last.focus();
          }
        } else if (!active || !profilePopoverRef.contains(active) || active === last) {
          ev.preventDefault();
          first.focus();
        }
        return;
      }
      if (ev.key !== "Escape") return;
      if (showHubMenu()) {
        setTopOverlay({ kind: "none" });
        hubMenuTriggerRef?.focus();
      } else if (showSelfProfile() || activeOtherProfile() !== null) {
        closeProfilePopover(true);
      }
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    const onVisibilityChange = () =>
      setWindowVisible(document.visibilityState !== "hidden");
    const onFocus = () => setWindowVisible(true);
    const onBlur = () => setWindowVisible(false);
    const prevLobbyVisibility = window.__LOBBY_VISIBILITY__;
    window.__LOBBY_VISIBILITY__ = (visible: boolean) => {
      prevLobbyVisibility?.(visible);
      setWindowVisible(Boolean(visible));
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    return () => {
      if (markReadRetryTimer) {
        clearTimeout(markReadRetryTimer);
        markReadRetryTimer = null;
      }
      resizeObs?.disconnect();
      window.removeEventListener("resize", syncCompact);
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      window.__LOBBY_VISIBILITY__ = prevLobbyVisibility;
    };
  });

  // Reset all session drafts whenever leaving the loggedIn state
  createEffect(
    () => hostState().auth.status,
    (status) => {
      if (status !== "loggedIn") {
        authSessionGen += 1;
        if (markReadRetryTimer) {
          clearTimeout(markReadRetryTimer);
          markReadRetryTimer = null;
        }
        markReadRetryDelayMs = 1500;
        claimSessionGen += 1;
        claimInFlight = false;
        logoutInFlight = false;
        setHandleDraft("");
        setSuggestedHandle((prev) => generateHandlePhrase(prev));
        setOnboardingDisplayNameDraft("");
        setIsClaimingHandle(false);
        setIsLoggingOut(false);
        setEditingDisplayName(false);
        setDisplayNameDraft("");
        setStatusDraft("");
        setStatusEdited(false);
        setSharedGroups([]);
        setDoorPickerMode(null);
        setTopOverlay({ kind: "none" });
        lastProfileTriggerEl = null;
        lastProfileTriggerTestId = null;
        setShowNewOrg(false);
        setOrgHandleDraft("");
        setOrgNameDraft("");
        setActiveOrgManage(null);
        setOrgInviteUserDraft("");
        setShowNewRoom(false);
        setRoomNameDraft("");
        setRoomOrgDraft("");
        setShowNewField(false);
        setFieldTitleDraft("");
        setFieldSlugDraft("");
        setFieldOwnerDraft("");
        setFieldVisibilityDraft("private");
        setFieldRoomDraft("");
        setMessageDraft("");
        setRoomDrafts({});
        sendingRoomsSync.clear();
        setSendingRooms(new Set<string>());
        lastDraftRoomId = "";
        setTargetAgentMachine(false);
        setSelectedMachineHandle(null);
        setCustomTargetDraft("");
        setShowCustomTarget(false);
        setShowRoomDrawer(false);
        setRoomInviteDraft("");
        setMachineNodeDraft("");
        setActiveMachineId(null);
        setMachineEnrollRoomDraft("");
        setCopiedToken(null);
        lastMarkedRoom = "";
        lastMarkedSeq = 0;
      }
    },
  );

  // Refresh or clear other-user profile popover when the human roster updates
  createEffect(
    () => ({
      loggedIn: hostState().auth.status === "loggedIn",
      humans: snapshot().humans,
    }),
    ({ loggedIn, humans }) => {
      if (!loggedIn) return;
      const other = activeOtherProfile();
      if (other) {
        const updated = humans.find((h) => h.id === other.id) ?? null;
        if (!updated) {
          lastProfileTriggerEl = null;
          lastProfileTriggerTestId = null;
          setTopOverlay({ kind: "none" });
        } else {
          setTopOverlay({ kind: "otherProfile", entry: updated });
        }
      }
    },
  );

  // Move keyboard focus into UserProfilePopover whenever it opens or switches target
  const profileDialogTargetKey = createMemo<string | null>(() => {
    if (showSelfProfile()) return "self";
    const other = activeOtherProfile();
    return other ? `other:${other.id}` : null;
  });

  createEffect(
    () => profileDialogTargetKey(),
    (key) => {
      if (!key) return;
      const focusInside = () => {
        const dialog = profilePopoverRef;
        if (!dialog) return;
        const active = document.activeElement;
        if (active && dialog.contains(active)) return;
        const preferred =
          dialog.querySelector<HTMLElement>(
            'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
          ) ?? dialog;
        preferred.focus();
      };
      focusInside();
      queueMicrotask(focusInside);
    },
  );

  // Prune stale group IDs whenever org/room membership changes
  createEffect(
    () => validGroupIds(),
    (valid) => {
      setSharedGroups((prev) => {
        const pruned = prev.filter((g) => valid.has(g));
        return pruned.length === prev.length ? prev : pruned;
      });
    },
  );

  // Sync presence drafts when server myPresence changes and user isn't actively typing
  createEffect(
    () => ({ p: myPresence(), valid: validGroupIds() }),
    ({ p, valid }) => {
      if (!statusEdited()) {
        setStatusDraft(p?.summary.statusText ?? "");
      }
      if (p?.visibility === "shared" && p.audience?.groups) {
        setSharedGroups(p.audience.groups.filter((g) => valid.has(g)));
      }
      if (p) {
        setDoorPickerMode(null);
      }
    },
  );

  const currentDoor = createMemo<DoorMode>(() => {
    const picker = doorPickerMode();
    if (picker === "shared") return "shared";
    const p = myPresence();
    if (!p) return "off";
    return p.visibility;
  });

  // Keep per-room message drafts synchronized when switching active rooms
  createEffect(
    () => snapshot().activeRoom?.roomId ?? "",
    (nextRoomId) => {
      if (nextRoomId === lastDraftRoomId) return;
      if (lastDraftRoomId) {
        const prev = lastDraftRoomId;
        const current = messageDraft();
        setRoomDrafts((map) => ({ ...map, [prev]: current }));
      }
      setMessageDraft(nextRoomId ? (roomDrafts()[nextRoomId] ?? "") : "");
      lastDraftRoomId = nextRoomId;
    },
  );

  const activeRoomObj = createMemo<Room | null>(() => {
    const active = snapshot().activeRoom;
    if (!active) return null;
    return (
      snapshot().rooms.find((r) => r.roomId === active.roomId) ?? {
        roomId: active.roomId,
        name: active.roomId,
        orgUser: null,
        createdBy: "",
        createdAt: "",
      }
    );
  });

  const orgByUsrId = createMemo(() => {
    const map = new Map<string, Organization>();
    for (const org of snapshot().orgs) {
      map.set(org.usrId, org);
    }
    return map;
  });

  const roomUnread = (room: Room): number => {
    const active = snapshot().activeRoom;
    if (active && active.roomId === room.roomId) {
      return Math.max(0, active.lastSeq - active.readSeq);
    }
    const prog = hostState().roomProgress[room.roomId];
    if (!prog) return 0;
    return Math.max(0, prog.lastSeq - prog.readSeq);
  };

  const ownedMachines = createMemo(() => {
    const myId = me()?.usrId;
    if (!myId) return [];
    const orgIds = new Set(snapshot().orgs.map((o) => o.usrId));
    return snapshot().machines.filter(
      (w) => w.owner === myId || orgIds.has(w.owner),
    );
  });

  const isRoomManager = createMemo(() => {
    const myId = me()?.usrId;
    const room = activeRoomObj();
    if (!myId || !room) return false;
    if (room.createdBy === myId) return true;
    if (room.orgUser) {
      const org = orgByUsrId().get(room.orgUser);
      if (org && (org.role === "owner" || org.role === "admin")) return true;
    }
    const detail = hostState().activeRoomDetail;
    if (detail && detail.roomId === room.roomId) {
      return detail.members.some(
        (m) =>
          m.memberUser === myId && (m.role === "owner" || m.role === "admin"),
      );
    }
    return false;
  });

  const canDeleteMessage = (msg: RoomMessage): boolean => {
    if (msg.deleted) return false;
    const myId = me()?.usrId;
    if (!myId) return false;
    if (isRoomManager()) return true;
    if (msg.senderKind === "human" && msg.senderId === myId) return true;
    if (msg.senderKind === "machine") {
      return ownedMachines().some((w) => w.id === msg.senderId);
    }
    return false;
  };

  const knownHandle = (usrId: string): string | null =>
    knownHandleForUser(usrId, {
      me: me(),
      humans: snapshot().humans,
      activeRoomDetail: hostState().activeRoomDetail,
      orgDetails: hostState().orgDetails,
      activeRoom: snapshot().activeRoom,
    });

  const humanLabel = (entry: HumanEntry): string => {
    const profile = me();
    if (profile && entry.id === profile.usrId) {
      if (profile.displayName && profile.handle) {
        return `${profile.displayName} (@${profile.handle})`;
      }
      if (profile.handle) return `@${profile.handle}`;
      if (profile.displayName) return profile.displayName;
      return "自分";
    }
    return humanIdentityLabel(humanIdentity(entry, knownHandle(entry.id)));
  };

  const openHumanProfile = (
    entry: HumanEntry,
    triggerEl?: HTMLElement | null,
  ) => {
    lastProfileTriggerEl =
      triggerEl ??
      (document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null);
    lastProfileTriggerTestId = `human-${entry.id}`;
    const profile = me();
    if (profile && entry.id === profile.usrId) {
      setTopOverlay({ kind: "selfProfile" });
    } else {
      setTopOverlay({ kind: "otherProfile", entry });
    }
  };

  const effectiveStatusText = (): string | null =>
    statusDraft().trim() || null;

  const presenceExposure = createMemo(() =>
    describePresenceExposure({
      myPresence: myPresence(),
      orgs: snapshot().orgs,
      rooms: snapshot().rooms,
      meHandle: me()?.handle ?? null,
      frontDoorShowPresence: snapshot().frontDoorShowPresence ?? null,
      draftStatusText: statusDraft(),
      statusEdited: statusEdited(),
    }),
  );

  const headerStatusPill = createMemo(() =>
    describeHeaderStatusPill({
      connection: snapshot().connection,
      me: me(),
      myPresence: myPresence(),
      hasPendingDraft: presenceExposure().hasPendingDraft,
    }),
  );

  const selfConnectionLiveness = createMemo<"connected" | "grace" | "offline">(
    () =>
      snapshot().connection.state === "connected"
        ? "connected"
        : snapshot().connection.state === "reconnecting"
          ? "grace"
          : "offline",
  );

  const selectDoor = async (mode: DoorMode) => {
    setNotice(null);
    if (mode === "off") {
      setDoorPickerMode(null);
      await props.bridge.send({ cmd: "clearMyPresence" });
      return;
    }
    if (mode === "shared") {
      const valid = validGroupIds();
      const existing = sharedGroups().filter(
        (g) => g.length > 0 && valid.has(g),
      );
      if (existing.length !== sharedGroups().length) {
        setSharedGroups(existing);
      }
      if (existing.length === 0) {
        const defaults = defaultPresenceGroups(
          snapshot().orgs,
          snapshot().rooms,
        );
        if (defaults.length === 0) {
          setDoorPickerMode("shared");
          setNotice({
            tone: "info",
            text: "指定公開にするには Organization または Channel に参加してください。",
          });
          return;
        }
        setSharedGroups(defaults);
        setDoorPickerMode(null);
        const res = await props.bridge.send({
          cmd: "setMyPresence",
          visibility: "shared",
          statusText: effectiveStatusText(),
          app: null,
          audienceGroups: defaults,
        });
        if (res.ok) setStatusEdited(false);
        return;
      }
      setDoorPickerMode(null);
      const res = await props.bridge.send({
        cmd: "setMyPresence",
        visibility: "shared",
        statusText: effectiveStatusText(),
        app: null,
        audienceGroups: existing,
      });
      if (res.ok) setStatusEdited(false);
      return;
    }
    setDoorPickerMode(null);
    const res = await props.bridge.send({
      cmd: "setMyPresence",
      visibility: mode,
      statusText: effectiveStatusText(),
      app: null,
    });
    if (res.ok) setStatusEdited(false);
  };

  const toggleSharedGroup = async (groupId: string) => {
    const valid = validGroupIds();
    const current = new Set(sharedGroups().filter((g) => valid.has(g)));
    if (current.has(groupId)) {
      current.delete(groupId);
    } else if (valid.has(groupId)) {
      current.add(groupId);
    }
    const next = Array.from(current);
    setSharedGroups(next);
    if (next.length > 0 && currentDoor() === "shared") {
      const res = await props.bridge.send({
        cmd: "setMyPresence",
        visibility: "shared",
        statusText: effectiveStatusText(),
        app: null,
        audienceGroups: next,
      });
      if (res.ok) setStatusEdited(false);
    } else if (next.length === 0) {
      setDoorPickerMode("shared");
    }
  };

  const submitPresenceText = async (ev: Event) => {
    ev.preventDefault();
    const door = currentDoor();
    const targetVisibility: Visibility = door === "off" ? "private" : door;
    const valid = validGroupIds();
    const validShared = sharedGroups().filter((g) => valid.has(g));
    if (validShared.length !== sharedGroups().length) {
      setSharedGroups(validShared);
    }
    if (targetVisibility === "shared" && validShared.length === 0) {
      setNotice({
        tone: "info",
        text: "公開先の Organization または Channel を 1 つ以上選んでください。",
      });
      return;
    }
    const res = await props.bridge.send({
      cmd: "setMyPresence",
      visibility: targetVisibility,
      statusText: effectiveStatusText(),
      app: null,
      audienceGroups:
        targetVisibility === "shared" ? validShared : undefined,
    });
    if (res.ok) setStatusEdited(false);
  };

  const needsHandleOnboarding = createMemo(
    () =>
      hostState().auth.status === "loggedIn" &&
      Boolean(me()) &&
      !me()!.handle,
  );
  const needsTermsAgreement = createMemo(() => {
    const profile = me();
    return Boolean(
      hostState().auth.status === "loggedIn" &&
        profile?.requiredTermsVersion &&
        profile.termsVersion !== profile.requiredTermsVersion,
    );
  });
  const blockedUserIds = createMemo(
    () => new Set((snapshot().blockedUsers ?? []).map((u) => u.usrId)),
  );
  const visibleActiveMessages = createMemo(() => {
    const hidden = hiddenReportedMsgIds();
    const blocked = blockedUserIds();
    return (activeRoom()?.messages ?? []).filter((m) => {
      if (hidden.has(m.msgId)) return false;
      if (m.senderKind === "human" && blocked.has(m.senderId)) return false;
      return true;
    });
  });
  const canModerateMessage = (msg: RoomMessage): boolean => {
    if (msg.deleted) return false;
    const myId = me()?.usrId;
    if (!myId) return false;
    if (msg.senderKind === "human") {
      return msg.senderId !== myId && msg.senderId !== "deleted";
    }
    return !ownedMachines().some((w) => w.id === msg.senderId);
  };
  const openExternalLegal = (path: "/terms" | "/privacy" | "/support") => {
    void props.bridge.send({
      cmd: "openExternal",
      url: `https://hub.anycreative.tech${path}`,
    });
  };
  const submitAcceptTerms = async () => {
    if (!termsAcceptedDraft() || isAcceptingTerms() || logoutInFlight) return;
    setIsAcceptingTerms(true);
    setNotice(null);
    try {
      const res = await props.bridge.send({
        cmd: "acceptTerms",
        version: me()?.requiredTermsVersion ?? undefined,
      });
      if (res.ok) {
        setTermsAcceptedDraft(false);
      }
    } finally {
      setIsAcceptingTerms(false);
    }
  };
  const submitReport = async (ev: Event) => {
    ev.preventDefault();
    const target = reportTarget();
    if (!target || isSubmittingReport()) return;
    setIsSubmittingReport(true);
    const detail = reportDetail().trim() || null;
    try {
      if (target.kind === "message") {
        const res = await props.bridge.send({
          cmd: "reportMessage",
          roomId: target.roomId,
          msgId: target.msgId,
          reason: reportReason(),
          detail,
        });
        if (res.ok) {
          setHiddenReportedMsgIds((prev) => new Set([...prev, target.msgId]));
          if (reportTarget() === target) {
            setReportTarget(null);
            setReportDetail("");
            if (
              target.senderUsrId &&
              !blockedUserIds().has(target.senderUsrId)
            ) {
              setPostReportBlockCandidate({
                usrId: target.senderUsrId,
                label: target.senderLabel,
              });
            }
          }
          setNotice({
            tone: "info",
            text: "通報を受け付けました（24時間以内に確認します）。",
          });
        }
      } else {
        const res = await props.bridge.send({
          cmd: "reportUser",
          user: target.usrId,
          reason: reportReason(),
          detail,
        });
        if (res.ok) {
          if (reportTarget() === target) {
            setReportTarget(null);
            setReportDetail("");
            if (!blockedUserIds().has(target.usrId)) {
              setPostReportBlockCandidate({
                usrId: target.usrId,
                label: target.label,
              });
            }
          }
          setNotice({
            tone: "info",
            text: "通報を受け付けました（24時間以内に確認します）。",
          });
        }
      }
    } finally {
      setIsSubmittingReport(false);
    }
  };
  const triggerBlockUser = async (usrId: string, label: string) => {
    const res = await props.bridge.send({ cmd: "blockUser", user: usrId });
    if (res.ok) {
      setPostReportBlockCandidate(null);
      if (activeOtherProfile()?.id === usrId) {
        setTopOverlay({ kind: "none" });
      }
      setNotice({ tone: "info", text: `${label} をブロックしました。` });
    }
  };
  createEffect(
    () => needsHandleOnboarding(),
    (onboarding) => {
      if (onboarding) {
        setTopOverlay({ kind: "none" });
        lastProfileTriggerEl = null;
        lastProfileTriggerTestId = null;
      }
    },
  );
  const showsEndpointOnLogin = createMemo(
    () =>
      hostState().hub.unisonEndpoint.trim() !==
      DEFAULT_PRODUCTION_UNISON_ENDPOINT,
  );
  const normalizedHandleDraft = createMemo(() =>
    normalizeHandleDraft(handleDraft()),
  );
  const isHandleDraftValid = createMemo(() =>
    isStrictCanonicalHandle(normalizedHandleDraft()),
  );
  const handlePreviewState = createMemo<"empty" | "ok" | "invalid">(() => {
    const clean = normalizedHandleDraft();
    if (!clean) return "empty";
    return isHandleDraftValid() ? "ok" : "invalid";
  });

  const triggerLogout = () => {
    if (logoutInFlight) return;
    claimSessionGen += 1;
    claimInFlight = false;
    logoutInFlight = true;
    setIsClaimingHandle(false);
    setTermsAcceptedDraft(false);
    setIsAcceptingTerms(false);
    setHiddenReportedMsgIds(new Set<string>());
    setReportTarget(null);
    setReportDetail("");
    setPostReportBlockCandidate(null);
    setIsLoggingOut(true);
    setNotice(null);
    setTopOverlay({ kind: "none" });
    void props.bridge.send({ cmd: "logout" }).finally(() => {
      logoutInFlight = false;
      setIsLoggingOut(false);
    });
  };

  const submitClaimHandle = async (ev: Event) => {
    ev.preventDefault();
    const clean = normalizedHandleDraft();
    if (
      !isStrictCanonicalHandle(clean) ||
      claimInFlight ||
      isClaimingHandle() ||
      logoutInFlight ||
      isLoggingOut()
    ) {
      return;
    }
    if (needsTermsAgreement() && !termsAcceptedDraft()) {
      setNotice({ tone: "error", text: "利用規約への同意が必要です。" });
      return;
    }
    const mustAcceptTerms = needsTermsAgreement();
    const requiredVersion = me()?.requiredTermsVersion ?? undefined;
    const displayName = onboardingDisplayNameDraft().trim();
    const gen = claimSessionGen;
    claimInFlight = true;
    setIsClaimingHandle(true);
    setNotice(null);
    try {
      if (mustAcceptTerms) {
        const termsRes = await props.bridge.send({
          cmd: "acceptTerms",
          version: requiredVersion,
        });
        if (
          !termsRes.ok ||
          gen !== claimSessionGen ||
          hostState().auth.status !== "loggedIn" ||
          logoutInFlight
        ) {
          return;
        }
        setTermsAcceptedDraft(false);
      }
      const res = await props.bridge.send({
        cmd: "claimInitialHandle",
        handle: clean,
      });
      if (
        gen !== claimSessionGen ||
        hostState().auth.status !== "loggedIn" ||
        logoutInFlight
      ) {
        return;
      }
      if (res.ok) {
        setHandleDraft("");
        if (displayName.length > 0) {
          const nameRes = await props.bridge.send({
            cmd: "updateDisplayName",
            displayName,
          });
          if (
            gen === claimSessionGen &&
            hostState().auth.status === "loggedIn" &&
            !logoutInFlight &&
            nameRes.ok
          ) {
            setOnboardingDisplayNameDraft("");
          }
        }
      }
    } finally {
      if (gen === claimSessionGen) {
        claimInFlight = false;
        setIsClaimingHandle(false);
      }
    }
  };

  const submitDisplayName = async (ev: Event) => {
    ev.preventDefault();
    const val = displayNameDraft().trim();
    const res = await props.bridge.send({
      cmd: "updateDisplayName",
      displayName: val.length > 0 ? val : null,
    });
    if (res.ok) {
      setEditingDisplayName(false);
    }
  };

  const submitCreateOrg = async (ev: Event) => {
    ev.preventDefault();
    const handle = orgHandleDraft().trim().replace(/^@/, "");
    if (!handle) return;
    const name = orgNameDraft().trim();
    const res = await props.bridge.send({
      cmd: "createOrg",
      handle,
      displayName: name.length > 0 ? name : null,
    });
    if (res.ok) {
      setOrgHandleDraft("");
      setOrgNameDraft("");
      setShowNewOrg(false);
    }
  };

  const submitCreateRoom = async (ev: Event) => {
    ev.preventDefault();
    const name = roomNameDraft().trim();
    if (!name) return;
    const org = roomOrgDraft().trim();
    const res = await props.bridge.send({
      cmd: "createRoom",
      name,
      org: org.length > 0 ? org : null,
    });
    if (res.ok) {
      setRoomNameDraft("");
      setRoomOrgDraft("");
      setShowNewRoom(false);
    }
  };

  const manageableOrgs = createMemo(() =>
    snapshot().orgs.filter((o) => canManageOrg(o.role)),
  );

  const eligibleFieldRooms = createMemo<Room[]>(() => {
    const owner = fieldOwnerDraft().trim();
    const standardRooms = snapshot().rooms.filter((r) => {
      const k = r.kind ?? "standard";
      return k === "standard" || k === "";
    });
    if (owner.length > 0) {
      const selectedOrg = snapshot().orgs.find((o) => o.handle === owner);
      if (!selectedOrg) return [];
      return standardRooms.filter((r) => r.orgUser === selectedOrg.usrId);
    }
    const myId = me()?.usrId;
    if (!myId) return [];
    return standardRooms.filter(
      (r) => !r.orgUser && r.createdBy === myId,
    );
  });

  createEffect(
    () => eligibleFieldRooms(),
    (eligible) => {
      const cur = fieldRoomDraft();
      if (cur && !eligible.some((r) => r.roomId === cur)) {
        setFieldRoomDraft("");
      }
    },
  );

  const fieldRecordsList = createMemo<FieldRecord[]>(
    () => snapshot().fieldRecords ?? [],
  );

  const unmatchedLiveFields = createMemo<FieldEntry[]>(() => {
    const records = fieldRecordsList();
    return snapshot().fields.filter(
      (entry) => !records.some((r) => r.canonicalAddress === entry.id),
    );
  });

  const totalFieldsCount = createMemo(
    () => fieldRecordsList().length + unmatchedLiveFields().length,
  );

  const submitCreateField = async (ev: Event) => {
    ev.preventDefault();
    const title = fieldTitleDraft().trim();
    if (!title) {
      setNotice({
        tone: "error",
        text: "Field 名を入力してください。",
      });
      return;
    }
    const slug = normalizeFieldSlug(fieldSlugDraft());
    if (slug.length > 0 && !/^[a-z0-9][a-z0-9-]{0,62}$/.test(slug)) {
      setNotice({
        tone: "error",
        text: "~slug は小文字英数とハイフン（先頭は英数）にしてください。",
      });
      return;
    }
    const owner = fieldOwnerDraft().trim();
    const rawRoom = fieldRoomDraft().trim();
    const roomId =
      rawRoom.length > 0 &&
      eligibleFieldRooms().some((r) => r.roomId === rawRoom)
        ? rawRoom
        : null;
    const res = await props.bridge.send({
      cmd: "createField",
      handle: owner.length > 0 ? owner : null,
      slug,
      title,
      description: null,
      visibility: fieldVisibilityDraft(),
      roomId,
    });
    if (res.ok) {
      setFieldTitleDraft("");
      setFieldSlugDraft("");
      setFieldOwnerDraft("");
      setFieldVisibilityDraft("private");
      setFieldRoomDraft("");
      setShowNewField(false);
    }
  };

  const activeRoomMachineHandles = createMemo<string[]>(() => {
    const active = snapshot().activeRoom;
    const detail = hostState().activeRoomDetail;
    if (!active || !detail || detail.roomId !== active.roomId) return [];
    return enrolledMachineHandles(detail);
  });

  const activeTarget = createMemo<string | null>(() => {
    if (targetAgentMachine()) return "agent@machine";
    const picked = selectedMachineHandle();
    if (picked && activeRoomMachineHandles().includes(picked)) {
      return `agent@${picked}`;
    }
    const custom = customTargetDraft().trim();
    return showCustomTarget() && custom.length > 0 ? custom : null;
  });

  const nodeHandleByNodeId = createMemo(() => {
    const map = new Map<string, string>();
    for (const n of snapshot().discoveredNodes ?? []) {
      if (n.nodeId && n.handle) map.set(n.nodeId, n.handle);
    }
    const detail = hostState().activeRoomDetail;
    if (detail?.machineHandles) {
      for (const [nid, h] of Object.entries(detail.machineHandles)) {
        if (nid && h && !map.has(nid)) map.set(nid, h);
      }
    }
    return map;
  });

  const activeMachineView = createMemo(() =>
    resolveMachineInspector({
      machineId: activeMachineId(),
      machines: snapshot().machines,
      discoveredNodes: snapshot().discoveredNodes,
      rooms: snapshot().rooms,
      roomMachines: snapshot().roomMachines,
      orgs: snapshot().orgs,
      me: me(),
      activeRoomDetail: hostState().activeRoomDetail,
    }),
  );
  createEffect(
    () => {
      const active = snapshot().activeRoom;
      if (!active) return null;
      const highestDelivered =
        active.messages.length > 0
          ? active.messages[active.messages.length - 1]!.seq
          : 0;
      return {
        roomId: active.roomId,
        readSeq: active.readSeq,
        highestDelivered,
        retryTick: markReadRetryTick(),
        canMarkRead:
          windowVisible() &&
          !isModalProfileSheet() &&
          !needsHandleOnboarding() &&
          !needsTermsAgreement() &&
          reportTarget() === null &&
          postReportBlockCandidate() === null &&
          activeMachineView() === null,
      };
    },
    (info) => {
      if (!info) {
        if (markReadRetryTimer) {
          clearTimeout(markReadRetryTimer);
          markReadRetryTimer = null;
        }
        markReadRetryDelayMs = 1500;
        lastMarkedRoom = "";
        lastMarkedSeq = 0;
        return;
      }
      if (info.roomId !== lastMarkedRoom) {
        if (markReadRetryTimer) {
          clearTimeout(markReadRetryTimer);
          markReadRetryTimer = null;
        }
        markReadRetryDelayMs = 1500;
        lastMarkedRoom = info.roomId;
        lastMarkedSeq = info.readSeq;
      }
      if (!info.canMarkRead) return;
      if (markReadRetryTimer !== null) return;
      if (
        info.highestDelivered > info.readSeq &&
        info.highestDelivered > lastMarkedSeq
      ) {
        const targetRoom = info.roomId;
        const targetSeq = info.highestDelivered;
        const prevSeq = lastMarkedSeq;
        const sentGen = authSessionGen;
        lastMarkedSeq = targetSeq;
        void props.bridge
          .send({
            cmd: "markRead",
            roomId: targetRoom,
            seq: targetSeq,
          })
          .then((res) => {
            if (authSessionGen !== sentGen || lastMarkedRoom !== targetRoom) {
              return;
            }
            if (res.ok) {
              markReadRetryDelayMs = 1500;
              return;
            }
            if (lastMarkedSeq === targetSeq) {
              lastMarkedSeq = Math.min(prevSeq, info.readSeq);
              if (!markReadRetryTimer) {
                const delay = markReadRetryDelayMs;
                markReadRetryDelayMs = Math.min(delay * 2, 30_000);
                markReadRetryTimer = setTimeout(() => {
                  markReadRetryTimer = null;
                  if (authSessionGen === sentGen && lastMarkedRoom === targetRoom) {
                    setMarkReadRetryTick((n) => n + 1);
                  }
                }, delay);
              }
            }
          });
      }
    },
  );

  const copyToClipboard = async (value: string, key: string) => {
    try {
      await navigator.clipboard?.writeText(value);
    } catch {
      // Ignore permission error in headless / embedded environments
    }
    setCopiedToken(key);
    setTimeout(() => {
      if (copiedToken() === key) setCopiedToken(null);
    }, 1500);
  };

  const openChannelForMachine = (roomId: string, handle: string | null) => {
    setActiveMachineId(null);
    setShowCustomTarget(false);
    if (handle) {
      setTargetAgentMachine(false);
      setSelectedMachineHandle(handle);
    } else {
      setSelectedMachineHandle(null);
      setTargetAgentMachine(true);
    }
    void props.bridge.send({ cmd: "selectRoom", roomId });
  };

  const isSendingCurrentRoom = createMemo(() => {
    const active = snapshot().activeRoom;
    return active ? sendingRooms().has(active.roomId) : false;
  });

  const sendCurrentMessage = async () => {
    const active = snapshot().activeRoom;
    if (!active) return;
    const roomId = active.roomId;
    if (sendingRoomsSync.has(roomId) || sendingRooms().has(roomId)) return;
    const rawDraft = messageDraft();
    const body = rawDraft.trim();
    if (!body) return;
    const target = resolveMessageTarget(
      activeTarget(),
      body,
      activeRoomMachineHandles(),
    );
    const sentGen = authSessionGen;
    sendingRoomsSync.add(roomId);
    setSendingRooms((prev) => new Set([...prev, roomId]));
    setMessageDraft("");
    setRoomDrafts((map) => ({ ...map, [roomId]: "" }));
    try {
      const res = await props.bridge.send({
        cmd: "sendMessage",
        roomId,
        body,
        target,
      });
      if (!res.ok && authSessionGen === sentGen && hostState().auth.status === "loggedIn") {
        if (snapshot().activeRoom?.roomId === roomId) {
          if (!messageDraft()) {
            setMessageDraft(rawDraft);
            setRoomDrafts((map) => ({ ...map, [roomId]: rawDraft }));
          }
        } else if (!roomDrafts()[roomId]) {
          setRoomDrafts((map) => ({ ...map, [roomId]: rawDraft }));
        }
      }
    } finally {
      if (authSessionGen === sentGen) {
        sendingRoomsSync.delete(roomId);
        setSendingRooms((prev) => {
          const next = new Set(prev);
          next.delete(roomId);
          return next;
        });
      }
    }
  };

  return (
    <div
      class={`lobby-surface${props.class ? ` ${props.class}` : ""}`}
      ref={(el) => (surfaceRef = el)}
      data-theme={resolvedTheme()}
      data-testid="lobby-surface"
    >
      <Show
        when={
          hostState().auth.status === "loggedIn" && !needsHandleOnboarding()
        }
      >
        <header
          class="lobby-topbar"
          inert={isModalProfileSheet() ? true : undefined}
        >
          <div class="lobby-brand lobby-brand-lockup">
            <HubBrandIcon />
            <span class="lobby-brand-word" aria-hidden="true">
              Hub
            </span>
          </div>

          <div class="lobby-topbar-actions">
            <button
              type="button"
              class="lobby-status-pill"
              ref={(el) => (statusPillTriggerRef = el)}
              data-open={showSelfProfile() ? "true" : "false"}
              data-testid="status-pill-trigger"
              aria-haspopup="dialog"
              aria-expanded={showSelfProfile() ? "true" : "false"}
              aria-label={headerStatusPill().ariaLabel}
              onClick={() => {
                if (showSelfProfile()) {
                  closeProfilePopover(true);
                } else {
                  lastProfileTriggerEl = statusPillTriggerRef ?? null;
                  lastProfileTriggerTestId = "status-pill-trigger";
                  setTopOverlay({ kind: "selfProfile" });
                }
              }}
            >
              <PresenceRingDot
                liveness={selfConnectionLiveness()}
                visibility={myPresence()?.visibility ?? null}
              />
              <span class="lobby-status-pill-main">
                <span
                  class="lobby-status-pill-lead"
                  data-warn={headerStatusPill().isWarning ? "true" : "false"}
                >
                  {headerStatusPill().leadText}
                </span>
                <Show when={headerStatusPill().subText} keyed>
                  {(sub) => (
                    <>
                      <span class="lobby-status-pill-sep" aria-hidden="true">
                        ·
                      </span>
                      <span class="lobby-status-pill-sub">{sub}</span>
                    </>
                  )}
                </Show>
              </span>
              <Show when={headerStatusPill().hasPendingDraft}>
                <span
                  class="lobby-status-pill-dirty"
                  title="未保存の変更あり"
                  aria-hidden="true"
                />
              </Show>
              <span class="lobby-status-pill-chevron" aria-hidden="true">
                ▾
              </span>
            </button>

            <div
              class="lobby-hub-menu-wrap"
              ref={(el) => (hubMenuWrapRef = el)}
            >
              <button
                type="button"
                class="lobby-hub-menu-trigger"
                ref={(el) => (hubMenuTriggerRef = el)}
                data-testid="hub-menu-trigger"
                aria-label="Hub メニュー"
                title="Hub メニュー"
                aria-expanded={showHubMenu() ? "true" : "false"}
                onClick={() => {
                  const next = !showHubMenu();
                  if (next) {
                    closeProfilePopover(false);
                    setTopOverlay({ kind: "hubMenu" });
                    queueMicrotask(() => {
                      hubMenuWrapRef
                        ?.querySelector<HTMLElement>('[data-testid="refresh-btn"]')
                        ?.focus();
                    });
                  } else {
                    setTopOverlay({ kind: "none" });
                  }
                }}
              >
                ⋯
              </button>
              <Show when={showHubMenu()}>
                <div
                  class="lobby-hub-menu-popover"
                  role="group"
                  aria-label="Hub メニュー"
                  data-testid="hub-menu-popover"
                >
                  <button
                    type="button"
                    class="lobby-hub-menu-item"
                    data-testid="refresh-btn"
                    onClick={() => {
                      setTopOverlay({ kind: "none" });
                      hubMenuTriggerRef?.focus();
                      void props.bridge.send({ cmd: "refresh" });
                    }}
                  >
                    更新
                  </button>
                  <button
                    type="button"
                    class="lobby-hub-menu-item lobby-hub-menu-item-danger"
                    data-testid="logout-btn"
                    onClick={triggerLogout}
                  >
                    ログアウト
                  </button>
                </div>
              </Show>
            </div>
          </div>
        </header>
      </Show>

      <Show when={notice()} keyed>
        {(item) => (
          <div
            class="lobby-notice"
            data-tone={item.tone}
            data-testid="lobby-notice"
            inert={isModalProfileSheet() ? true : undefined}
            role={
              isProfileOpen()
                ? undefined
                : item.tone === "error"
                  ? "alert"
                  : "status"
            }
          >
            <span>{item.text}</span>
            <button
              type="button"
              class="lobby-btn lobby-btn-quiet"
              aria-label="通知を閉じる"
              onClick={() => setNotice(null)}
            >
              閉じる
            </button>
          </div>
        )}
      </Show>

      <Show
        when={hostState().auth.status === "loggedIn"}
        fallback={
          <main class="lobby-auth-stage">
            <section class="lobby-auth-card" aria-labelledby="lobby-auth-title">
              <div class="lobby-auth-hero">
                <HubBrandIcon size="hero" />
                <h1 id="lobby-auth-title" class="lobby-auth-heading">
                  Chronista Hub
                </h1>
                <p class="lobby-auth-tagline">
                  人とマシンと場の、息遣いのインデックス。
                </p>
              </div>

              <div class="lobby-auth-pillars" aria-label="Chronista Hub でできること">
                <div class="lobby-auth-pillar">
                  <span class="lobby-auth-pillar-icon" aria-hidden="true">
                    <SectionIcon kind="people" />
                  </span>
                  <div class="lobby-auth-pillar-body">
                    <span class="lobby-auth-pillar-title">People</span>
                    <span class="lobby-auth-pillar-desc">
                      仲間の「いま」を静かに感じる
                    </span>
                  </div>
                </div>
                <div class="lobby-auth-pillar">
                  <span class="lobby-auth-pillar-icon" aria-hidden="true">
                    <SectionIcon kind="machines" />
                  </span>
                  <div class="lobby-auth-pillar-body">
                    <span class="lobby-auth-pillar-title">Machines</span>
                    <span class="lobby-auth-pillar-desc">
                      自分のマシンや AI エージェントとつながる
                    </span>
                  </div>
                </div>
                <div class="lobby-auth-pillar">
                  <span class="lobby-auth-pillar-icon" aria-hidden="true">
                    <SectionIcon kind="channels" />
                  </span>
                  <div class="lobby-auth-pillar-body">
                    <span class="lobby-auth-pillar-title">Channels</span>
                    <span class="lobby-auth-pillar-desc">
                      チームや仲間と会話・呼びかけをする
                    </span>
                  </div>
                </div>
              </div>

              <div class="lobby-auth-creo-box">
                <div class="lobby-auth-creo-title">
                  <span class="lobby-auth-creo-dot" aria-hidden="true" />
                  <span>Creo ID ではじめます</span>
                </div>
                <p class="lobby-auth-creo-desc">
                  Chronista の共通アカウントです。Google・Apple・Discord
                  などのアカウントでそのまま始められます（このアプリから初めて使う方も自動で登録されます）。
                </p>
              </div>

              <Show when={showsEndpointOnLogin()}>
                <div class="lobby-endpoint-tag" data-testid="hub-endpoint">
                  <span>Hub</span>
                  <span>{hostState().hub.unisonEndpoint}</span>
                </div>
              </Show>

              <Show when={hostState().auth.error} keyed>
                {(err) => (
                  <p
                    class="lobby-auth-error"
                    role="alert"
                    data-testid="auth-error"
                  >
                    {describeHubError(err, "general")}
                  </p>
                )}
              </Show>

              <Show
                when={hostState().auth.status === "loggingIn"}
                fallback={
                  <div class="lobby-auth-actions">
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-primary lobby-btn-full lobby-btn-lg"
                      data-testid="login-start"
                      onClick={() => {
                        setNotice(null);
                        void props.bridge.send({ cmd: "startLogin" });
                      }}
                    >
                      Creo ID で続ける
                    </button>
                    <p class="lobby-auth-helper">
                      ログイン後に @handle を決めて利用を始めます
                    </p>
                    <div class="lobby-inline-row" data-testid="login-legal-links">
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="login-terms-link"
                        onClick={() => openExternalLegal("/terms")}
                      >
                        利用規約
                      </button>
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="login-privacy-link"
                        onClick={() => openExternalLegal("/privacy")}
                      >
                        プライバシー
                      </button>
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="login-support-link"
                        onClick={() => openExternalLegal("/support")}
                      >
                        サポート
                      </button>
                    </div>
                  </div>
                }
              >
                <div class="lobby-auth-waiting" data-testid="login-waiting">
                  <span>ブラウザで Creo ID の認証完了を待っています…</span>
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-full"
                    data-testid="login-cancel"
                    onClick={() =>
                      void props.bridge.send({ cmd: "cancelLogin" })
                    }
                  >
                    キャンセル
                  </button>
                </div>
              </Show>
            </section>
          </main>
        }
      >
        <Show
          when={!needsHandleOnboarding() && !needsTermsAgreement()}
          fallback={
            <Show
              when={needsHandleOnboarding()}
              fallback={
                <main
                  class="lobby-onboarding-stage"
                  data-testid="terms-agreement-stage"
                >
                  <section
                    class="lobby-onboarding-card"
                    aria-labelledby="lobby-terms-title"
                  >
                    <h1
                      id="lobby-terms-title"
                      class="lobby-onboarding-heading"
                    >
                      利用規約への同意
                    </h1>
                    <p class="lobby-onboarding-hint">
                      不適切な投稿、嫌がらせ、差別的表現、違法コンテンツ、スパム行為は禁止です。通報された内容は 24 時間以内に確認し、必要に応じて削除・利用停止を行います。
                    </p>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="terms-stage-link"
                      onClick={() => openExternalLegal("/terms")}
                    >
                      利用規約全文を読む（hub.anycreative.tech/terms） ↗
                    </button>
                    <label class="lobby-inline-row">
                      <input
                        type="checkbox"
                        data-testid="terms-stage-checkbox"
                        checked={termsAcceptedDraft()}
                        onChange={(ev) =>
                          setTermsAcceptedDraft(ev.currentTarget.checked)
                        }
                      />
                      <span>利用規約に同意する</span>
                    </label>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-primary lobby-btn-full lobby-btn-lg"
                      data-testid="terms-stage-submit"
                      disabled={
                        !termsAcceptedDraft() ||
                        isAcceptingTerms() ||
                        isLoggingOut()
                      }
                      onClick={() => void submitAcceptTerms()}
                    >
                      同意してはじめる
                    </button>
                    <div class="lobby-onboarding-footer">
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="terms-stage-logout"
                        disabled={isLoggingOut()}
                        onClick={triggerLogout}
                      >
                        ログアウト
                      </button>
                    </div>
                  </section>
                </main>
              }
            >
            <main
              class="lobby-onboarding-stage"
              data-testid="handle-onboarding-stage"
            >
              <section
                class="lobby-onboarding-card"
                aria-labelledby="lobby-onboarding-title"
              >
                <span class="lobby-onboarding-step">
                  Step 2 / 2 · プロフィール設定
                </span>
                <h1
                  id="lobby-onboarding-title"
                  class="lobby-onboarding-heading"
                >
                  あなたの @handle を決めましょう
                </h1>
                <p class="lobby-onboarding-lead">
                  Chronista Hub での住所になります。あとから設定で変更できます。
                </p>

                <form
                  class="lobby-onboarding-form"
                  data-testid="claim-handle-form"
                  onSubmit={(ev) => void submitClaimHandle(ev)}
                >
                  <div class="lobby-onboarding-field">
                    <label
                      class="lobby-onboarding-label"
                      for="onboarding-handle-input"
                    >
                      @handle（必須）
                    </label>
                    <div class="lobby-onboarding-input-wrap">
                      <span
                        class="lobby-onboarding-prefix"
                        aria-hidden="true"
                      >
                        @
                      </span>
                      <input
                        id="onboarding-handle-input"
                        type="text"
                        class="lobby-onboarding-input"
                        placeholder={suggestedHandle()}
                        aria-label="初回 handle"
                        data-testid="claim-handle-input"
                        autocomplete="off"
                        autocapitalize="none"
                        spellcheck={false}
                        value={handleDraft()}
                        onInput={(ev) => setHandleDraft(ev.currentTarget.value)}
                      />
                    </div>

                    <div class="lobby-onboarding-chips">
                      <button
                        type="button"
                        class="lobby-chip lobby-chip-accent"
                        data-testid="use-suggested-handle"
                        onClick={() => setHandleDraft(suggestedHandle())}
                      >
                        @{suggestedHandle()} を使う
                      </button>
                      <button
                        type="button"
                        class="lobby-chip"
                        data-testid="reroll-suggested-handle"
                        onClick={() =>
                          setSuggestedHandle((prev) =>
                            generateHandlePhrase(prev),
                          )
                        }
                      >
                        別の候補
                      </button>
                    </div>

                    <div
                      class="lobby-onboarding-preview"
                      data-testid="onboarding-handle-preview"
                    >
                      <span class="lobby-onboarding-preview-url">
                        hub.chronista.club/@
                        <strong>
                          {normalizedHandleDraft() || suggestedHandle()}
                        </strong>
                      </span>
                      <span
                        class="lobby-onboarding-preview-state"
                        data-state={handlePreviewState()}
                      >
                        {handlePreviewState() === "empty"
                          ? "未入力"
                          : handlePreviewState() === "ok"
                            ? "形式 OK"
                            : "形式エラー"}
                      </span>
                    </div>

                    <p class="lobby-onboarding-hint">
                      半角の英小文字・数字・ハイフン（先頭は英数字・最大 31 文字）
                    </p>
                  </div>

                  <div class="lobby-onboarding-field">
                    <label
                      class="lobby-onboarding-label"
                      for="onboarding-display-name-input"
                    >
                      表示名（任意）
                    </label>
                    <input
                      id="onboarding-display-name-input"
                      type="text"
                      class="lobby-input lobby-onboarding-text-input"
                      placeholder="例: Mako"
                      data-testid="onboarding-display-name-input"
                      value={onboardingDisplayNameDraft()}
                      onInput={(ev) =>
                        setOnboardingDisplayNameDraft(ev.currentTarget.value)
                      }
                    />
                    <p class="lobby-onboarding-hint">
                      People 一覧やチャットで表示される呼び名です
                    </p>
                  </div>

                  <Show when={needsTermsAgreement()}>
                    <div
                      class="lobby-onboarding-field"
                      data-testid="onboarding-terms-box"
                    >
                      <label class="lobby-inline-row">
                        <input
                          type="checkbox"
                          data-testid="onboarding-terms-checkbox"
                          checked={termsAcceptedDraft()}
                          onChange={(ev) =>
                            setTermsAcceptedDraft(ev.currentTarget.checked)
                          }
                        />
                        <span>
                          利用規約（不適切投稿・嫌がらせの禁止方針を含む）に同意する
                        </span>
                      </label>
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="onboarding-terms-link"
                        onClick={() => openExternalLegal("/terms")}
                      >
                        利用規約を読む（hub.anycreative.tech/terms） ↗
                      </button>
                    </div>
                  </Show>

                  <button
                    type="submit"
                    class="lobby-btn lobby-btn-primary lobby-btn-full lobby-btn-lg"
                    data-testid="claim-handle-submit"
                    disabled={
                      !isHandleDraftValid() ||
                      (needsTermsAgreement() && !termsAcceptedDraft()) ||
                      isClaimingHandle() ||
                      isLoggingOut()
                    }
                  >
                    この @handle で Hub をはじめる
                  </button>
                </form>

                <div class="lobby-onboarding-footer">
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-quiet"
                    data-testid="onboarding-logout"
                    disabled={isLoggingOut()}
                    onClick={triggerLogout}
                  >
                    別のアカウントでやり直す
                  </button>
                </div>
              </section>
            </main>
            </Show>
          }
        >
        <div
          class="lobby-workspace"
          inert={isModalProfileSheet() ? true : undefined}
          data-room-open={
            activeMachineView() || snapshot().activeRoom ? "true" : "false"
          }
        >
          {/* Left / Ambient Column: People, Machines, Fields, Channels, Organizations */}
          <aside class="lobby-ambient-column" aria-label="オンライン一覧と場所">
            {/* 1. People */}
            <section class="lobby-section" data-testid="roster-people">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  <SectionIcon kind="people" />
                  <span>People ({snapshot().humans.length})</span>
                </h2>
              </div>
              <div class="lobby-roster-list">
                <For
                  each={snapshot().humans}
                  fallback={
                    <span class="lobby-muted">
                      オンラインのユーザーはいません
                    </span>
                  }
                >
                  {(entry: HumanEntry) => (
                    <button
                      type="button"
                      class="lobby-roster-row lobby-roster-row-clickable"
                      data-testid={`human-${entry.id}`}
                      onClick={(ev) =>
                        openHumanProfile(entry, ev.currentTarget)
                      }
                    >
                      <div class="lobby-roster-main">
                        <PresenceRingDot
                          liveness={entry.liveness}
                          visibility={entry.visibility}
                          exposeA11y={true}
                          title={
                            entry.liveness === "connected" ? "接続中" : "猶予中"
                          }
                        />
                        <div class="lobby-roster-text">
                          <span class="lobby-roster-primary">
                            {humanLabel(entry)}
                          </span>
                          <Show when={entry.summary.statusText} keyed>
                            {(st) => <span class="lobby-roster-sub">{st}</span>}
                          </Show>
                        </div>
                      </div>
                      <div class="lobby-inline-row">
                        <Show when={entry.summary.app} keyed>
                          {(app) => <span class="lobby-badge">{app}</span>}
                        </Show>
                      </div>
                    </button>
                  )}
                </For>
              </div>
            </section>

            <section class="lobby-section" data-testid="roster-machines">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  <SectionIcon kind="machines" />
                  <span>Machines ({snapshot().machines.length})</span>
                </h2>
              </div>
              <div class="lobby-roster-list">
                <For
                  each={snapshot().machines}
                  fallback={
                    <span class="lobby-muted">稼働中の Machine はありません</span>
                  }
                >
                  {(machine: MachineEntry) => {
                    const laneCount = () =>
                      machine.summary.activeLanes ?? machine.summary.lanes.length;
                    const handle = () => nodeHandleByNodeId().get(machine.id);
                    const selected = () => activeMachineId() === machine.id;
                    return (
                      <button
                        type="button"
                        class="lobby-roster-row lobby-roster-row-clickable"
                        data-selected={selected() ? "true" : "false"}
                        data-testid={`machine-${machine.id}`}
                        onClick={() => {
                          setMachineEnrollRoomDraft("");
                          setActiveMachineId(selected() ? null : machine.id);
                        }}
                      >
                        <div class="lobby-roster-main">
                          <PresenceRingDot
                            liveness={machine.liveness}
                            visibility={machine.visibility}
                            exposeA11y={true}
                            title={
                              machine.liveness === "connected"
                                ? "接続中"
                                : "猶予中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {machine.summary.name ?? machine.id}
                            </span>
                            <span class="lobby-roster-sub">
                              {handle() ? `@${handle()}` : machine.id}
                            </span>
                          </div>
                        </div>
                        <div class="lobby-inline-row">
                          <Show when={laneCount() > 0}>
                            <span class="lobby-badge">
                              {laneCount()} lanes
                            </span>
                          </Show>
                          <Show when={machine.summary.hasMachineAgent}>
                            <span class="lobby-badge lobby-badge-agent">
                              Machine Agent
                            </span>
                          </Show>
                        </div>
                      </button>
                    );
                  }}
                </For>
              </div>
            </section>

            <Show when={hostState().features?.fields === true}>
              <section class="lobby-section" data-testid="roster-fields">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  <SectionIcon kind="fields" />
                  <span>Fields ({totalFieldsCount()})</span>
                </h2>
                <Show when={me()?.handle}>
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-quiet"
                    data-testid="toggle-new-field"
                    onClick={() => setShowNewField(!showNewField())}
                  >
                    + Field
                  </button>
                </Show>
              </div>

              <Show when={showNewField()}>
                <form
                  class="lobby-card"
                  data-testid="create-field-form"
                  onSubmit={(ev) => void submitCreateField(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="Field 名 (例: Midnight Burst)"
                    aria-label="Field 名"
                    data-testid="create-field-title"
                    value={fieldTitleDraft()}
                    onInput={(ev) => setFieldTitleDraft(ev.currentTarget.value)}
                  />
                  <div
                    class="lobby-tilde-input"
                    data-testid="create-field-slug-box"
                  >
                    <span class="lobby-tilde-prefix" aria-hidden="true">
                      ~
                    </span>
                    <input
                      type="text"
                      class="lobby-input"
                      placeholder={fieldSlugPlaceholder(
                        fieldTitleDraft(),
                        fieldVisibilityDraft(),
                      )}
                      aria-label="Field slug (任意)"
                      data-testid="create-field-slug"
                      value={fieldSlugDraft()}
                      onInput={(ev) =>
                        setFieldSlugDraft(ev.currentTarget.value)
                      }
                    />
                  </div>
                  <Show when={manageableOrgs().length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="Field 名義"
                      data-testid="create-field-owner"
                      value={fieldOwnerDraft()}
                      onChange={(ev) => {
                        setFieldOwnerDraft(ev.currentTarget.value);
                        setFieldRoomDraft("");
                      }}
                    >
                      <option value="">@{me()?.handle}</option>
                      <For each={manageableOrgs()}>
                        {(org) => (
                          <option value={org.handle}>@{org.handle}</option>
                        )}
                      </For>
                    </select>
                  </Show>
                  <select
                    class="lobby-select"
                    aria-label="Field 公開範囲"
                    data-testid="create-field-visibility"
                    value={fieldVisibilityDraft()}
                    onChange={(ev) =>
                      setFieldVisibilityDraft(
                        ev.currentTarget.value as Visibility,
                      )
                    }
                  >
                    <option value="private">非公開</option>
                    <option value="shared">限定公開</option>
                    <option value="public">公開</option>
                  </select>
                  <Show when={eligibleFieldRooms().length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="関連 Channel"
                      data-testid="create-field-room"
                      value={fieldRoomDraft()}
                      onChange={(ev) =>
                        setFieldRoomDraft(ev.currentTarget.value)
                      }
                    >
                      <option value="">関連 Channel なし</option>
                      <For each={eligibleFieldRooms()}>
                        {(r) => <option value={r.roomId}># {r.name}</option>}
                      </For>
                    </select>
                  </Show>
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-field-submit"
                    >
                      Field を作成
                    </button>
                  </div>
                </form>
              </Show>

              <div class="lobby-roster-list">
                <Show
                  when={totalFieldsCount() > 0}
                  fallback={
                    <span class="lobby-muted">Field はまだありません</span>
                  }
                >
                  <For each={fieldRecordsList()}>
                    {(rec: FieldRecord) => (
                      <div
                        class="lobby-roster-row"
                        data-testid={`field-${rec.canonicalAddress}`}
                      >
                        <div class="lobby-roster-main">
                          <PresenceRingDot
                            liveness={rec.liveness}
                            visibility={rec.visibility}
                            exposeA11y={true}
                            title={
                              rec.liveness === "connected"
                                ? "LIVE"
                                : rec.liveness === "grace"
                                  ? "猶予中"
                                  : "待機中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {rec.title}
                            </span>
                            <span class="lobby-roster-sub">
                              {rec.canonicalAddress}
                              <Show when={rec.performer} keyed>
                                {(perf) => <> · {perf}</>}
                              </Show>
                            </span>
                          </div>
                        </div>
                        <div class="lobby-inline-row">
                          <Show
                            when={
                              rec.occupancy !== null &&
                              rec.occupancy !== undefined
                            }
                            fallback={
                              <span class="lobby-badge">
                                {rec.liveness === "connected"
                                  ? "LIVE"
                                  : rec.liveness === "grace"
                                    ? "猶予中"
                                    : "待機中"}
                              </span>
                            }
                          >
                            <span class="lobby-badge">{rec.occupancy} 人</span>
                          </Show>
                          <button
                            type="button"
                            class="lobby-btn lobby-btn-quiet"
                            data-testid={`open-field-${rec.slug}`}
                            onClick={() =>
                              void props.bridge.send({
                                cmd: "openFieldWeb",
                                canonicalAddress: rec.canonicalAddress,
                              })
                            }
                          >
                            会場
                          </button>
                          <Show
                            when={canManageField(rec, me(), snapshot().orgs)}
                          >
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid={`delete-field-${rec.slug}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "deleteField",
                                  field: rec.fieldId,
                                })
                              }
                            >
                              削除
                            </button>
                          </Show>
                        </div>
                      </div>
                    )}
                  </For>
                  <For each={unmatchedLiveFields()}>
                    {(field: FieldEntry) => (
                      <div
                        class="lobby-roster-row"
                        data-testid={`field-${field.id}`}
                      >
                        <div class="lobby-roster-main">
                          <PresenceRingDot
                            liveness={field.liveness}
                            visibility={field.visibility}
                            exposeA11y={true}
                            title={
                              field.liveness === "connected"
                                ? "接続中"
                                : "猶予中"
                            }
                          />
                          <div class="lobby-roster-text">
                            <span class="lobby-roster-primary">
                              {field.summary.title ?? field.id}
                            </span>
                            <Show when={field.summary.performer} keyed>
                              {(perf) => (
                                <span class="lobby-roster-sub">{perf}</span>
                              )}
                            </Show>
                          </div>
                        </div>
                        <Show
                          when={
                            field.summary.occupancy !== null &&
                            field.summary.occupancy !== undefined
                          }
                        >
                          <span class="lobby-badge">
                            {field.summary.occupancy} 人
                          </span>
                        </Show>
                      </div>
                    )}
                  </For>
                </Show>
              </div>
            </section>
            </Show>

            {/* 4. Channels (@handle#slug / #channel) */}
            <section class="lobby-section" data-testid="channels-section">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  <SectionIcon kind="channels" />
                  <span>Channels ({snapshot().rooms.length})</span>
                </h2>
                <button
                  type="button"
                  class="lobby-btn lobby-btn-quiet"
                  data-testid="toggle-new-room"
                  onClick={() => setShowNewRoom(!showNewRoom())}
                >
                  + Channel
                </button>
              </div>

              <Show when={snapshot().roomInvites.length > 0}>
                <div class="lobby-roster-list" data-testid="room-invites-tray">
                  <For each={snapshot().roomInvites}>
                    {(inv: Invite) => {
                      const roomId = inv.roomId ?? "";
                      return (
                        <div
                          class="lobby-invite-row"
                          data-testid={`room-invite-${roomId}`}
                        >
                          <span>
                            Channel 招待: {inviteLabel(inv)}
                            <Show when={atHandle(inv.inviterHandle)} keyed>
                              {(by) => (
                                <span class="lobby-muted"> from {by}</span>
                              )}
                            </Show>
                          </span>
                          <div class="lobby-inline-row">
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-primary"
                              data-testid={`accept-room-${roomId}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "acceptRoomInvite",
                                  roomId,
                                })
                              }
                            >
                              参加
                            </button>
                            <button
                              type="button"
                              class="lobby-btn"
                              data-testid={`decline-room-${roomId}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "cancelRoomInvite",
                                  roomId,
                                  user: me()?.usrId ?? inv.inviteeUser,
                                })
                              }
                            >
                              辞退
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>

              <Show when={showNewRoom()}>
                <form
                  class="lobby-card"
                  data-testid="create-room-form"
                  onSubmit={(ev) => void submitCreateRoom(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="Channel 名"
                    aria-label="Channel 名"
                    data-testid="create-room-name"
                    value={roomNameDraft()}
                    onInput={(ev) => setRoomNameDraft(ev.currentTarget.value)}
                  />
                  <Show when={snapshot().orgs.length > 0}>
                    <select
                      class="lobby-select"
                      aria-label="所属 Organization"
                      data-testid="create-room-org"
                      value={roomOrgDraft()}
                      onChange={(ev) =>
                        setRoomOrgDraft(ev.currentTarget.value)
                      }
                    >
                      <option value="">独立 Channel</option>
                      <For each={snapshot().orgs}>
                        {(org) => (
                          <option value={org.handle}>@{org.handle}</option>
                        )}
                      </For>
                    </select>
                  </Show>
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-room-submit"
                    >
                      Channel を作成
                    </button>
                  </div>
                </form>
              </Show>

              <div class="lobby-room-list" data-testid="rooms-list">
                <For
                  each={snapshot().rooms}
                  fallback={
                    <span class="lobby-muted">
                      参加中の Channel はありません
                    </span>
                  }
                >
                  {(room: Room) => {
                    const selected = () =>
                      !activeMachineView() &&
                      snapshot().activeRoom?.roomId === room.roomId;
                    const unread = () => roomUnread(room);
                    const org = () =>
                      room.orgUser ? orgByUsrId().get(room.orgUser) : undefined;
                    return (
                      <button
                        type="button"
                        class="lobby-room-item"
                        data-selected={selected() ? "true" : "false"}
                        data-testid={`room-item-${room.roomId}`}
                        onClick={() => {
                          setActiveMachineId(null);
                          void props.bridge.send({
                            cmd: "selectRoom",
                            roomId: room.roomId,
                          });
                        }}
                      >
                        <span class="lobby-inline-row">
                          <span># {room.name}</span>
                          <Show when={org()}>
                            {(o) => (
                              <span class="lobby-badge">@{o().handle}</span>
                            )}
                          </Show>
                        </span>
                        <Show when={unread() > 0}>
                          <span
                            class="lobby-unread-pill"
                            data-testid={`room-unread-${room.roomId}`}
                          >
                            {unread()}
                          </span>
                        </Show>
                      </button>
                    );
                  }}
                </For>
              </div>
            </section>

            {/* 5. Organizations (@org) */}
            <section class="lobby-section" data-testid="organizations-section">
              <div class="lobby-section-header">
                <h2 class="lobby-section-title">
                  <SectionIcon kind="organizations" />
                  <span>Organizations ({snapshot().orgs.length})</span>
                </h2>
                <Show when={me()?.handle}>
                  <button
                    type="button"
                    class="lobby-btn lobby-btn-quiet"
                    data-testid="toggle-new-org"
                    onClick={() => setShowNewOrg(!showNewOrg())}
                  >
                    + Org
                  </button>
                </Show>
              </div>

              <Show when={snapshot().orgInvites.length > 0}>
                <div class="lobby-roster-list" data-testid="org-invites-tray">
                  <For each={snapshot().orgInvites}>
                    {(inv: Invite) => {
                      const orgRef = inv.orgUser ?? "";
                      return (
                        <div
                          class="lobby-invite-row"
                          data-testid={`org-invite-${orgRef}`}
                        >
                          <span>
                            Org 招待: {inviteLabel(inv)}
                            <Show when={atHandle(inv.inviterHandle)} keyed>
                              {(by) => (
                                <span class="lobby-muted"> from {by}</span>
                              )}
                            </Show>
                          </span>
                          <div class="lobby-inline-row">
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-primary"
                              data-testid={`accept-org-${orgRef}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "acceptOrgInvite",
                                  handle: orgRef,
                                })
                              }
                            >
                              参加
                            </button>
                            <button
                              type="button"
                              class="lobby-btn"
                              data-testid={`decline-org-${orgRef}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "cancelOrgInvite",
                                  handle: orgRef,
                                  user: me()?.usrId ?? inv.inviteeUser,
                                })
                              }
                            >
                              辞退
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>

              <Show when={showNewOrg()}>
                <form
                  class="lobby-card"
                  data-testid="create-org-form"
                  onSubmit={(ev) => void submitCreateOrg(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="org handle (例: studio-team)"
                    aria-label="Organization handle"
                    data-testid="create-org-handle"
                    value={orgHandleDraft()}
                    onInput={(ev) =>
                      setOrgHandleDraft(ev.currentTarget.value)
                    }
                  />
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="表示名 (任意)"
                    aria-label="Organization 表示名"
                    data-testid="create-org-name"
                    value={orgNameDraft()}
                    onInput={(ev) => setOrgNameDraft(ev.currentTarget.value)}
                  />
                  <div class="lobby-inline-row">
                    <button
                      type="submit"
                      class="lobby-btn lobby-btn-primary"
                      data-testid="create-org-submit"
                    >
                      Org を作成
                    </button>
                  </div>
                </form>
              </Show>

              <Show
                when={snapshot().orgs.length > 0}
                fallback={
                  <Show when={snapshot().orgInvites.length === 0}>
                    <span class="lobby-muted">
                      所属している Organization はありません
                    </span>
                  </Show>
                }
              >
                <div class="lobby-chip-wrap" data-testid="orgs-list">
                  <For each={snapshot().orgs}>
                    {(org) => (
                      <button
                        type="button"
                        class="lobby-chip"
                        data-active={
                          activeOrgManage() === org.handle ? "true" : "false"
                        }
                        data-testid={`org-chip-${org.handle}`}
                        onClick={() => {
                          const next =
                            activeOrgManage() === org.handle
                              ? null
                              : org.handle;
                          setActiveOrgManage(next);
                          if (next) {
                            void props.bridge.send({
                              cmd: "getOrgDetail",
                              handle: next,
                            });
                          }
                        }}
                      >
                        @{org.handle}
                      </button>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={activeOrgManage()} keyed>
                {(orgHandle) => {
                  // 権限は Org 一覧の role で決める（詳細の取得中にフォームがチラつかない）。
                  const canManage = () =>
                    canManageOrg(
                      snapshot().orgs.find((o) => o.handle === orgHandle)?.role,
                    );
                  const detail = () => hostState().orgDetails[orgHandle];
                  return (
                    <div class="lobby-card" data-testid="org-manage-card">
                      <span class="lobby-muted">@{orgHandle} のメンバー</span>
                      <Show when={!detail()}>
                        <span
                          class="lobby-muted"
                          data-testid="org-members-loading"
                        >
                          読み込み中…
                        </span>
                      </Show>
                      <For each={detail()?.members ?? []}>
                        {(member) => (
                          <div
                            class="lobby-inline-row"
                            data-testid={`org-member-${member.memberUser}`}
                          >
                            <span>{memberLabel(member, me())}</span>
                            <span class="lobby-badge">{member.role}</span>
                          </div>
                        )}
                      </For>

                      <Show when={(detail()?.invites.length ?? 0) > 0}>
                        <span class="lobby-muted">招待中</span>
                        <For each={detail()?.invites ?? []}>
                          {(inv: Invite) => (
                            <div
                              class="lobby-inline-row"
                              data-testid={`org-pending-${inv.inviteeUser}`}
                            >
                              <span>{inviteeLabel(inv)}</span>
                              <Show when={canManage()}>
                                <button
                                  type="button"
                                  class="lobby-btn"
                                  data-testid={`cancel-org-invite-${inv.inviteeUser}`}
                                  onClick={() =>
                                    void props.bridge.send({
                                      cmd: "cancelOrgInvite",
                                      handle: orgHandle,
                                      user: inv.inviteeUser,
                                    })
                                  }
                                >
                                  取消
                                </button>
                              </Show>
                            </div>
                          )}
                        </For>
                      </Show>

                      <Show when={canManage()}>
                        <form
                          data-testid="org-invite-form"
                          onSubmit={(ev) => {
                            ev.preventDefault();
                            const u = orgInviteUserDraft().trim();
                            if (!u) return;
                            void props.bridge
                              .send({
                                cmd: "inviteOrgMember",
                                handle: orgHandle,
                                user: u,
                                role: "member",
                              })
                              .then((r) => {
                                if (r.ok) setOrgInviteUserDraft("");
                              });
                          }}
                        >
                          <span class="lobby-muted">
                            @{orgHandle} にメンバーを招待
                          </span>
                          <div class="lobby-inline-row">
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="@handle"
                              aria-label="Org 招待先"
                              value={orgInviteUserDraft()}
                              onInput={(ev) =>
                                setOrgInviteUserDraft(ev.currentTarget.value)
                              }
                            />
                            <button type="submit" class="lobby-btn">
                              招待
                            </button>
                          </div>
                        </form>
                      </Show>
                    </div>
                  );
                }}
              </Show>
            </section>
          </aside>

          {/* Right / Active Machine Inspector or Channel Mailbox Pane */}
          <main class="lobby-room-column" aria-label="詳細・Channel チャット">
            <Show
              when={activeMachineView()}
              fallback={
                <Show
                  when={activeRoom()?.roomId}
                  keyed
                  fallback={
                    <div class="lobby-room-empty" data-testid="no-active-room">
                      <span>Channel または Machine を選択してください</span>
                    </div>
                  }
                >
              {(activeRoomId: string) => (
                <>
                  <div class="lobby-room-header">
                    <div class="lobby-inline-row">
                      <strong># {activeRoomObj()?.name ?? activeRoomId}</strong>
                      <Show when={!activeRoom()?.subscribed}>
                        <span class="lobby-muted">同期中…</span>
                      </Show>
                    </div>
                    <div class="lobby-inline-row">
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="room-drawer-toggle"
                        aria-expanded={showRoomDrawer() ? "true" : "false"}
                        onClick={() => {
                          const next = !showRoomDrawer();
                          setShowRoomDrawer(next);
                          if (next) {
                            void props.bridge.send({
                              cmd: "getRoomDetail",
                              roomId: activeRoomId,
                            });
                          }
                        }}
                      >
                        詳細
                      </button>
                      <button
                        type="button"
                        class="lobby-btn lobby-btn-quiet"
                        data-testid="room-close-btn"
                        onClick={() => {
                          setShowRoomDrawer(false);
                          void props.bridge.send({
                            cmd: "selectRoom",
                            roomId: null,
                          });
                        }}
                      >
                        閉じる
                      </button>
                    </div>
                  </div>

                  <div class="lobby-room-body">
                    <div class="lobby-messages-pane">
                      <div
                        class="lobby-messages-scroll"
                        data-testid="room-messages"
                      >
                        <For
                          each={visibleActiveMessages()}
                          fallback={
                            <span class="lobby-muted">
                              メッセージはまだありません
                            </span>
                          }
                        >
                          {(msg: RoomMessage) => (
                            <article
                              class="lobby-msg"
                              data-sender-kind={msg.senderKind}
                              data-tombstone={msg.deleted ? "true" : "false"}
                              data-testid={`msg-seq-${msg.seq}`}
                            >
                              <div class="lobby-msg-meta">
                                <div class="lobby-msg-meta-left">
                                  <span>#{msg.seq}</span>
                                  <Show when={msg.senderKind === "machine"}>
                                    <span class="lobby-badge">Machine</span>
                                  </Show>
                                  <span data-testid={`msg-sender-${msg.seq}`}>
                                    {senderLabel(
                                      msg,
                                      me(),
                                      hostState().activeRoomDetail?.roomId ===
                                        msg.roomId
                                        ? hostState().activeRoomDetail?.members
                                        : [],
                                      hostState().activeRoomDetail?.roomId ===
                                        msg.roomId
                                        ? hostState().activeRoomDetail
                                            ?.machineHandles
                                        : undefined,
                                    )}
                                  </span>
                                  <Show
                                    when={!msg.deleted ? msg.target : null}
                                    keyed
                                  >
                                    {(target) => (
                                      <span
                                        class="lobby-msg-target"
                                        data-testid={`msg-target-${msg.seq}`}
                                      >
                                        → {target}
                                      </span>
                                    )}
                                  </Show>
                                </div>

                                <Show when={canDeleteMessage(msg)}>
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid={`delete-msg-${msg.msgId}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "deleteMessage",
                                        roomId: activeRoomId,
                                        msgId: msg.msgId,
                                      })
                                    }
                                  >
                                    削除
                                  </button>
                                </Show>
                                <Show when={canModerateMessage(msg)}>
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid={`report-msg-${msg.msgId}`}
                                    onClick={() => {
                                      setReportReason("inappropriate");
                                      setReportDetail("");
                                      setReportTarget({
                                        kind: "message",
                                        roomId: activeRoomId,
                                        msgId: msg.msgId,
                                        senderLabel: senderLabel(
                                          msg,
                                          me(),
                                          hostState().activeRoomDetail
                                            ?.roomId === msg.roomId
                                            ? hostState().activeRoomDetail
                                                ?.members
                                            : [],
                                          hostState().activeRoomDetail
                                            ?.roomId === msg.roomId
                                            ? hostState().activeRoomDetail
                                                ?.machineHandles
                                            : undefined,
                                        ),
                                        senderUsrId:
                                          msg.senderKind === "human" &&
                                          msg.senderId !== "deleted"
                                            ? msg.senderId
                                            : null,
                                      });
                                    }}
                                  >
                                    通報
                                  </button>
                                  <Show
                                    when={
                                      msg.senderKind === "human" &&
                                      msg.senderId !== "deleted"
                                    }
                                  >
                                    <button
                                      type="button"
                                      class="lobby-btn lobby-btn-quiet"
                                      data-testid={`block-msg-sender-${msg.msgId}`}
                                      onClick={() =>
                                        void triggerBlockUser(
                                          msg.senderId,
                                          senderLabel(
                                            msg,
                                            me(),
                                            hostState().activeRoomDetail
                                              ?.roomId === msg.roomId
                                              ? hostState().activeRoomDetail
                                                  ?.members
                                              : [],
                                          ),
                                        )
                                      }
                                    >
                                      ブロック
                                    </button>
                                  </Show>
                                </Show>
                              </div>

                              <Show
                                when={!msg.deleted}
                                fallback={
                                  <p class="lobby-msg-body">
                                    削除されたメッセージ
                                  </p>
                                }
                              >
                                <p class="lobby-msg-body">{msg.body ?? ""}</p>
                              </Show>
                            </article>
                          )}
                        </For>
                      </div>

                      <form
                        class="lobby-composer"
                        data-testid="message-composer"
                        onSubmit={(ev) => {
                          ev.preventDefault();
                          void sendCurrentMessage();
                        }}
                      >
                        <div class="lobby-inline-row lobby-chip-wrap">
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={targetAgentMachine() ? "true" : "false"}
                            data-testid="target-agent-machine"
                            onClick={() => {
                              const next = !targetAgentMachine();
                              setTargetAgentMachine(next);
                              if (next) {
                                setSelectedMachineHandle(null);
                                setShowCustomTarget(false);
                              }
                            }}
                          >
                            → Machine Agent
                          </button>
                          <For each={activeRoomMachineHandles()}>
                            {(handle) => (
                              <button
                                type="button"
                                class="lobby-chip"
                                data-active={
                                  selectedMachineHandle() === handle
                                    ? "true"
                                    : "false"
                                }
                                data-testid={`target-machine-${handle}`}
                                onClick={() => {
                                  const next =
                                    selectedMachineHandle() === handle
                                      ? null
                                      : handle;
                                  setSelectedMachineHandle(next);
                                  if (next) {
                                    setTargetAgentMachine(false);
                                    setShowCustomTarget(false);
                                  }
                                }}
                              >
                                → @{handle}
                              </button>
                            )}
                          </For>
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={showCustomTarget() ? "true" : "false"}
                            data-testid="target-custom-toggle"
                            onClick={() => {
                              const next = !showCustomTarget();
                              setShowCustomTarget(next);
                              if (next) {
                                setTargetAgentMachine(false);
                                setSelectedMachineHandle(null);
                              }
                            }}
                          >
                            宛先指定…
                          </button>
                          <Show when={showCustomTarget()}>
                            <input
                              type="text"
                              class="lobby-input lobby-target-custom-input"
                              placeholder="agent@..."
                              aria-label="メッセージの target"
                              data-testid="target-custom-input"
                              value={customTargetDraft()}
                              onInput={(ev) =>
                                setCustomTargetDraft(ev.currentTarget.value)
                              }
                            />
                          </Show>
                        </div>

                        <div class="lobby-inline-row">
                          <textarea
                            class="lobby-textarea"
                            rows={1}
                            placeholder="メッセージを入力 (Enter で送信 / Shift+Enter で改行)"
                            aria-label="メッセージ本文"
                            data-testid="message-input"
                            value={messageDraft()}
                            onInput={(ev) => {
                              const next = ev.currentTarget.value;
                              setMessageDraft(next);
                              const roomId = snapshot().activeRoom?.roomId;
                              if (roomId) {
                                setRoomDrafts((map) => ({ ...map, [roomId]: next }));
                              }
                            }}
                            onKeyDown={(ev) => {
                              if (
                                ev.key === "Enter" &&
                                !ev.shiftKey &&
                                !ev.isComposing
                              ) {
                                ev.preventDefault();
                                void sendCurrentMessage();
                              }
                            }}
                          />
                          <button
                            type="submit"
                            class="lobby-btn lobby-btn-primary"
                            data-testid="message-send"
                            disabled={
                              isSendingCurrentRoom() || !messageDraft().trim()
                            }
                          >
                            送信
                          </button>
                        </div>
                      </form>
                    </div>

                    {/* Channel Details Drawer */}
                    <Show when={showRoomDrawer()}>
                      <aside
                        class="lobby-drawer"
                        aria-label="Channel 詳細"
                        data-testid="room-drawer"
                      >
                        <div class="lobby-section">
                          <h3 class="lobby-section-title">メンバー</h3>
                          <div class="lobby-roster-list">
                            <For
                              each={hostState().activeRoomDetail?.members ?? []}
                              fallback={
                                <span class="lobby-muted">読み込み中…</span>
                              }
                            >
                              {(member) => (
                                <div class="lobby-inline-row">
                                  <span data-testid={`member-${member.memberUser}`}>
                                    {memberLabel(member, me())}
                                  </span>
                                  <span class="lobby-badge">{member.role}</span>
                                </div>
                              )}
                            </For>
                          </div>

                          <form
                            class="lobby-inline-row"
                            data-testid="room-invite-form"
                            onSubmit={(ev) => {
                              ev.preventDefault();
                              const u = roomInviteDraft().trim();
                              if (!u) return;
                              void props.bridge
                                .send({
                                  cmd: "inviteRoomMember",
                                  roomId: activeRoomId,
                                  user: u,
                                })
                                .then((r) => {
                                  if (r.ok) setRoomInviteDraft("");
                                });
                            }}
                          >
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="@handle を招待"
                              aria-label="Channel 招待先"
                              data-testid="room-invite-input"
                              value={roomInviteDraft()}
                              onInput={(ev) =>
                                setRoomInviteDraft(ev.currentTarget.value)
                              }
                            />
                            <button
                              type="submit"
                              class="lobby-btn"
                              data-testid="room-invite-submit"
                            >
                              招待
                            </button>
                          </form>
                        </div>

                        <div class="lobby-section">
                          <h3 class="lobby-section-title">参加中の Machines</h3>
                          <div class="lobby-roster-list">
                            <For
                              each={hostState().activeRoomDetail?.machines ?? []}
                              fallback={
                                <span class="lobby-muted">
                                  登録された Machine はありません
                                </span>
                              }
                            >
                              {(nodeId) => (
                                <div
                                  class="lobby-roster-row"
                                  data-testid={`enrolled-machine-${nodeId}`}
                                >
                                  <span>
                                    {enrolledMachineLabel(
                                      nodeId,
                                      hostState().activeRoomDetail
                                        ?.machineHandles,
                                    )}
                                  </span>
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid={`remove-machine-${nodeId}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "removeMachine",
                                        roomId: activeRoomId,
                                        nodeId,
                                      })
                                    }
                                  >
                                    外す
                                  </button>
                                </div>
                              )}
                            </For>
                          </div>

                          <Show when={ownedMachines().length > 0}>
                            <div class="lobby-chip-wrap">
                              <For each={ownedMachines()}>
                                {(w) => (
                                  <button
                                    type="button"
                                    class="lobby-chip"
                                    data-testid={`quick-enroll-${w.id}`}
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "addMachine",
                                        roomId: activeRoomId,
                                        nodeId: w.id,
                                      })
                                    }
                                  >
                                    + {w.summary.name ?? w.id}
                                  </button>
                                )}
                              </For>
                            </div>
                          </Show>

                          <form
                            class="lobby-inline-row"
                            data-testid="enroll-machine-form"
                            onSubmit={(ev) => {
                              ev.preventDefault();
                              const nd = machineNodeDraft().trim();
                              if (!nd) return;
                              void props.bridge
                                .send({
                                  cmd: "addMachine",
                                  roomId: activeRoomId,
                                  nodeId: nd,
                                })
                                .then((r) => {
                                  if (r.ok) setMachineNodeDraft("");
                                });
                            }}
                          >
                            <input
                              type="text"
                              class="lobby-input"
                              placeholder="nd_..."
                              aria-label="参加させる Machine node_id"
                              data-testid="enroll-machine-input"
                              value={machineNodeDraft()}
                              onInput={(ev) =>
                                setMachineNodeDraft(ev.currentTarget.value)
                              }
                            />
                            <button
                              type="submit"
                              class="lobby-btn"
                              data-testid="enroll-machine-submit"
                            >
                              追加
                            </button>
                          </form>
                        </div>

                        <Show when={me()}>
                          {(profile) => (
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-danger"
                              data-testid="leave-room-btn"
                              onClick={() => {
                                void props.bridge
                                  .send({
                                    cmd: "removeRoomMember",
                                    roomId: activeRoomId,
                                    user: profile().usrId,
                                  })
                                  .then((r) => {
                                    if (r.ok) {
                                      setShowRoomDrawer(false);
                                      return props.bridge.send({
                                        cmd: "selectRoom",
                                        roomId: null,
                                      });
                                    }
                                  });
                              }}
                            >
                              この Channel から退出
                            </button>
                          )}
                        </Show>
                      </aside>
                    </Show>
                  </div>
                </>
              )}
                </Show>
              }
            >
              {(m) => (
                <div
                  class="lobby-machine-detail"
                  data-testid="machine-detail-pane"
                >
                  <div class="lobby-room-header">
                    <div class="lobby-inline-row">
                      <span
                        class="presence-dot"
                        data-liveness={m().liveness}
                      />
                      <strong>{m().displayName}</strong>
                      <Show when={m().handle} keyed>
                        {(h) => <span class="lobby-badge">@{h}</span>}
                      </Show>
                      <Show when={m().hasMachineAgent}>
                        <span class="lobby-badge lobby-badge-agent">
                          Machine Agent
                        </span>
                      </Show>
                    </div>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="machine-detail-close"
                      onClick={() => setActiveMachineId(null)}
                    >
                      閉じる
                    </button>
                  </div>

                  <div class="lobby-machine-detail-scroll">
                    {/* 1. Agent Addresses */}
                    <section class="lobby-card" data-testid="machine-agent-card">
                      <h3 class="lobby-section-title">Agent 宛先・呼び出し</h3>
                      <div class="lobby-kv-list">
                        <Show
                          when={m().directAgentAddress}
                          keyed
                          fallback={
                            <span class="lobby-muted">
                              nodes handle 未登録のため個別宛先はまだありません（全体宛て{" "}
                              <code>agent@machine</code> で呼び出せます）。
                            </span>
                          }
                        >
                          {(addr) => (
                            <div class="lobby-copy-row">
                              <div class="lobby-roster-text">
                                <span class="lobby-muted">このマシン単体宛て</span>
                                <code data-testid="machine-direct-addr">
                                  {addr}
                                </code>
                                <Show when={m().mentionAddress} keyed>
                                  {(mention) => (
                                    <span class="lobby-muted">
                                      チャット先頭 <code>{mention}</code> でも送信可
                                    </span>
                                  )}
                                </Show>
                              </div>
                              <button
                                type="button"
                                class="lobby-btn"
                                data-testid="copy-machine-direct-addr"
                                onClick={() =>
                                  void copyToClipboard(addr, "direct")
                                }
                              >
                                {copiedToken() === "direct"
                                  ? "コピー済み"
                                  : "コピー"}
                              </button>
                            </div>
                          )}
                        </Show>

                        <div class="lobby-copy-row">
                          <div class="lobby-roster-text">
                            <span class="lobby-muted">
                              Channel 内の全参加マシン宛て
                            </span>
                            <code data-testid="machine-broadcast-addr">
                              {m().broadcastAgentAddress}
                            </code>
                          </div>
                          <button
                            type="button"
                            class="lobby-btn"
                            data-testid="copy-machine-broadcast-addr"
                            onClick={() =>
                              void copyToClipboard(
                                m().broadcastAgentAddress,
                                "broadcast",
                              )
                            }
                          >
                            {copiedToken() === "broadcast"
                              ? "コピー済み"
                              : "コピー"}
                          </button>
                        </div>
                      </div>
                    </section>

                    {/* 2. Identification & Connection */}
                    <section class="lobby-card" data-testid="machine-meta-card">
                      <h3 class="lobby-section-title">識別・接続ステータス</h3>
                      <dl class="lobby-dl">
                        <dt>在席状態</dt>
                        <dd>
                          {m().liveness === "connected"
                            ? "接続中"
                            : m().liveness === "grace"
                              ? "切断猶予中 (60s)"
                              : "未接続"}
                        </dd>
                        <dt>QUIC Relay</dt>
                        <dd>
                          {m().relayConnected
                            ? "直結オンライン（即時到達可）"
                            : "オフライン"}
                        </dd>
                        <dt>Node ID</dt>
                        <dd>
                          <div class="lobby-inline-row">
                            <code data-testid="machine-node-id">
                              {m().nodeId}
                            </code>
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid="copy-machine-node-id"
                              onClick={() =>
                                void copyToClipboard(m().nodeId, "nodeId")
                              }
                            >
                              {copiedToken() === "nodeId"
                                ? "コピー済み"
                                : "コピー"}
                            </button>
                          </div>
                        </dd>
                        <Show when={m().handle} keyed>
                          {(h) => (
                            <>
                              <dt>Handle</dt>
                              <dd>@{h}</dd>
                            </>
                          )}
                        </Show>
                        <Show when={m().ownerLabel} keyed>
                          {(owner) => (
                            <>
                              <dt>オーナー</dt>
                              <dd>{owner}</dd>
                            </>
                          )}
                        </Show>
                        <dt>公開範囲</dt>
                        <dd>{m().visibilityLabel}</dd>
                        <Show when={m().updatedAt} keyed>
                          {(ts) => (
                            <>
                              <dt>最終更新</dt>
                              <dd>{new Date(ts).toLocaleString("ja-JP")}</dd>
                            </>
                          )}
                        </Show>
                        <Show when={m().registeredAt} keyed>
                          {(reg) => (
                            <>
                              <dt>初回登録</dt>
                              <dd>{new Date(reg).toLocaleString("ja-JP")}</dd>
                            </>
                          )}
                        </Show>
                      </dl>
                    </section>

                    {/* 3. Active Lanes */}
                    <section class="lobby-card" data-testid="machine-lanes-card">
                      <h3 class="lobby-section-title">
                        稼働中 Lanes ({m().laneCount})
                      </h3>
                      <Show
                        when={m().lanes.length > 0}
                        fallback={
                          <span class="lobby-muted">
                            {m().laneCount > 0
                              ? `${m().laneCount} lanes 稼働中（詳細リスト未通知）`
                              : "稼働中の lane はありません"}
                          </span>
                        }
                      >
                        <ul class="lobby-mono-list">
                          <For each={m().lanes}>
                            {(lane) => <li>{lane}</li>}
                          </For>
                        </ul>
                      </Show>
                    </section>

                    {/* 4. Enrolled Channels + Quick Chat / Enroll */}
                    <section
                      class="lobby-card"
                      data-testid="machine-channels-card"
                    >
                      <h3 class="lobby-section-title">
                        参加中の Channels ({m().enrolledRooms.length})
                      </h3>
                      <div class="lobby-room-list">
                        <For
                          each={m().enrolledRooms}
                          fallback={
                            <span class="lobby-muted">
                              参加中の Channel はありません
                            </span>
                          }
                        >
                          {(room) => (
                            <button
                              type="button"
                              class="lobby-room-item"
                              data-testid={`machine-open-room-${room.roomId}`}
                              onClick={() =>
                                openChannelForMachine(room.roomId, m().handle)
                              }
                            >
                              <span># {room.name}</span>
                              <span class="lobby-badge">
                                {m().handle
                                  ? `→ @${m().handle} で開く`
                                  : "→ Machine Agent で開く"}
                              </span>
                            </button>
                          )}
                        </For>
                      </div>

                      <Show when={m().unenrolledStandardRooms.length > 0}>
                        <form
                          class="lobby-inline-row"
                          data-testid="machine-enroll-room-form"
                          onSubmit={(ev) => {
                            ev.preventDefault();
                            const targetRoomId =
                              machineEnrollRoomDraft() ||
                              m().unenrolledStandardRooms[0]?.roomId;
                            if (!targetRoomId) return;
                            void props.bridge
                              .send({
                                cmd: "addMachine",
                                roomId: targetRoomId,
                                nodeId: m().nodeId,
                              })
                              .then((res) => {
                                if (res.ok) setMachineEnrollRoomDraft("");
                              });
                          }}
                        >
                          <select
                            class="lobby-select"
                            aria-label="追加先 Channel"
                            data-testid="machine-enroll-room-select"
                            value={
                              machineEnrollRoomDraft() ||
                              m().unenrolledStandardRooms[0]?.roomId ||
                              ""
                            }
                            onChange={(ev) =>
                              setMachineEnrollRoomDraft(ev.currentTarget.value)
                            }
                          >
                            <For each={m().unenrolledStandardRooms}>
                              {(room) => (
                                <option value={room.roomId}>
                                  # {room.name}
                                </option>
                              )}
                            </For>
                          </select>
                          <button
                            type="submit"
                            class="lobby-btn"
                            data-testid="machine-enroll-room-submit"
                          >
                            Channel に追加
                          </button>
                        </form>
                      </Show>
                    </section>

                    {/* 5. Endpoints */}
                    <section
                      class="lobby-card"
                      data-testid="machine-endpoints-card"
                    >
                      <h3 class="lobby-section-title">
                        Endpoints ({m().endpoints.length})
                      </h3>
                      <Show
                        when={m().endpoints.length > 0}
                        fallback={
                          <span class="lobby-muted">
                            直接公開されている endpoint はありません（Hub Relay 経由）
                          </span>
                        }
                      >
                        <ul class="lobby-mono-list">
                          <For each={m().endpoints}>
                            {(ep) => <li>{ep}</li>}
                          </For>
                        </ul>
                      </Show>
                    </section>
                  </div>
                </div>
              )}
            </Show>
          </main>
        </div>

        {/* Unified UserProfilePopover / Compact Half-Sheet (Self & Other User) */}
        <Show when={showSelfProfile() || activeOtherProfile() !== null}>
          <div
            class="lobby-profile-layer"
            data-mode={showSelfProfile() ? "self" : "other"}
          >
            <div
              class="lobby-profile-popover"
              ref={(el) => (profilePopoverRef = el)}
              role="dialog"
              aria-modal={isCompactSurface() ? "true" : "false"}
              tabindex="-1"
              aria-label={
                showSelfProfile()
                  ? "自分のステータスとプロフィール"
                  : activeOtherProfile()
                    ? `${humanLabel(activeOtherProfile()!)} のプロフィール`
                    : "ステータスとプロフィール"
              }
              data-testid="user-profile-popover"
            >
              <div class="lobby-sheet-grabber" aria-hidden="true" />

              <Show when={notice()} keyed>
                {(item) => (
                  <div
                    class="lobby-notice"
                    data-tone={item.tone}
                    data-testid="profile-popover-notice"
                    role={item.tone === "error" ? "alert" : "status"}
                  >
                    <span>{item.text}</span>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      aria-label="通知を閉じる"
                      onClick={() => setNotice(null)}
                    >
                      閉じる
                    </button>
                  </div>
                )}
              </Show>

              <Show
                when={showSelfProfile()}
                fallback={
                  <Show when={activeOtherProfile()}>
                    {(entry) => {
                      const identity = () =>
                        humanIdentity(entry(), knownHandle(entry().id));
                      const validHandle = () => {
                        const h = identity().handle;
                        return h && isValidCanonicalHandle(h) ? h : null;
                      };
                      const statusSummary = () =>
                        entry().summary.statusText?.trim() ||
                        (entry().liveness === "connected"
                          ? "在席中"
                          : "切断猶予中");
                      return (
                        <>
                          <div class="lobby-profile-head">
                            <div class="lobby-profile-who-wrap">
                              <span
                                class="lobby-avatar"
                                data-testid="profile-avatar"
                              >
                                {avatarInitials(
                                  identity().displayName,
                                  identity().handle,
                                  "",
                                )}
                              </span>
                              <div class="lobby-profile-who">
                                <span class="lobby-profile-name">
                                  {identity().displayName ??
                                    humanIdentityLabel(identity())}
                                </span>
                                <Show
                                  when={
                                    identity().displayName && identity().handle
                                  }
                                  keyed
                                >
                                  {(h) => (
                                    <span
                                      class="lobby-profile-handle"
                                      data-testid="other-profile-handle"
                                    >
                                      @{h}
                                    </span>
                                  )}
                                </Show>
                                <span class="lobby-profile-handle">
                                  {entry().liveness === "connected"
                                    ? "オンライン"
                                    : "切断猶予中"}
                                </span>
                              </div>
                            </div>
                            <div class="lobby-inline-row">
                              <Show when={validHandle()}>
                                {(h) => (
                                  <button
                                    type="button"
                                    class="lobby-btn lobby-btn-quiet"
                                    data-testid="open-front-door-btn"
                                    onClick={() =>
                                      void props.bridge.send({
                                        cmd: "openFrontDoorWeb",
                                        handle: h(),
                                      })
                                    }
                                  >
                                    玄関
                                  </button>
                                )}
                              </Show>
                              <button
                                type="button"
                                class="lobby-btn lobby-btn-quiet"
                                data-testid="close-profile-popover"
                                onClick={() => closeProfilePopover(true)}
                              >
                                閉じる
                              </button>
                            </div>
                          </div>

                          <div class="lobby-exposure">
                            <div class="lobby-exposure-row">
                              <PresenceRingDot
                                liveness={entry().liveness}
                                visibility={entry().visibility}
                                exposeA11y={true}
                              />
                              <span class="lobby-exposure-text">
                                {statusSummary()}
                              </span>
                              <Show when={entry().summary.app} keyed>
                                {(app) => (
                                  <span class="lobby-badge">{app}</span>
                                )}
                              </Show>
                            </div>
                          </div>

                          <Show when={validHandle()}>
                            {(h) => (
                              <button
                                type="button"
                                class="lobby-btn lobby-btn-full"
                                data-testid="open-front-door-full-btn"
                                onClick={() =>
                                  void props.bridge.send({
                                    cmd: "openFrontDoorWeb",
                                    handle: h(),
                                  })
                                }
                              >
                                公開プロフィール（/@{h()}）を開く
                              </button>
                            )}
                          </Show>
                          <div class="lobby-inline-row">
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid="other-profile-report"
                              onClick={() => {
                                const label = humanIdentityLabel(identity());
                                setTopOverlay({ kind: "none" });
                                setReportReason("harassment");
                                setReportDetail("");
                                setReportTarget({
                                  kind: "user",
                                  usrId: entry().id,
                                  label,
                                });
                              }}
                            >
                              通報
                            </button>
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid="other-profile-block"
                              onClick={() =>
                                void triggerBlockUser(
                                  entry().id,
                                  humanIdentityLabel(identity()),
                                )
                              }
                            >
                              ブロック
                            </button>
                          </div>
                        </>
                      );
                    }}
                  </Show>
                }
              >
                <div class="lobby-profile-head">
                  <div class="lobby-profile-who-wrap">
                    <span class="lobby-avatar" data-testid="profile-avatar">
                      {avatarInitials(
                        me()?.displayName,
                        me()?.handle,
                        me()?.usrId ?? "me",
                        Boolean(me() && !me()!.handle),
                      )}
                    </span>
                    <div
                      class="lobby-profile-who"
                      data-testid="my-handle-display"
                    >
                      <Show
                        when={me()}
                        fallback={
                          <span class="lobby-muted">
                            プロフィールを同期しています…
                          </span>
                        }
                      >
                        {(profile) => (
                          <Show
                            when={profile().handle}
                            fallback={
                              <Show when={profile().displayName} keyed>
                                {(dn) => (
                                  <span class="lobby-profile-name">{dn}</span>
                                )}
                              </Show>
                            }
                          >
                            {(h) => (
                              <>
                                <span class="lobby-profile-name">
                                  {profile().displayName || `@${h()}`}
                                </span>
                                <Show when={Boolean(profile().displayName)}>
                                  <span class="lobby-profile-handle">
                                    @{h()}
                                  </span>
                                </Show>
                              </>
                            )}
                          </Show>
                        )}
                      </Show>
                    </div>
                  </div>

                  <div class="lobby-inline-row">
                    <Show when={me()}>
                      {(profile) => (
                        <>
                          <button
                            type="button"
                            class="lobby-btn lobby-btn-quiet"
                            data-testid="edit-display-name-btn"
                            onClick={() => {
                              setDisplayNameDraft(profile().displayName ?? "");
                              setEditingDisplayName(!editingDisplayName());
                            }}
                          >
                            表示名
                          </button>
                          <Show when={profile().handle !== null}>
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid="open-settings"
                              onClick={() =>
                                void props.bridge.send({ cmd: "openSettings" })
                              }
                            >
                              設定
                            </button>
                          </Show>
                        </>
                      )}
                    </Show>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="close-profile-popover"
                      onClick={() => closeProfilePopover(true)}
                    >
                      閉じる
                    </button>
                  </div>
                </div>

                <Show when={Boolean(me()) && editingDisplayName()}>
                  <form
                    class="lobby-inline-row"
                    data-testid="display-name-form"
                    onSubmit={(ev) => void submitDisplayName(ev)}
                  >
                    <input
                      type="text"
                      class="lobby-input"
                      placeholder="表示名 (空欄で解除)"
                      aria-label="表示名"
                      data-testid="display-name-input"
                      value={displayNameDraft()}
                      onInput={(ev) =>
                        setDisplayNameDraft(ev.currentTarget.value)
                      }
                    />
                    <button type="submit" class="lobby-btn lobby-btn-primary">
                      保存
                    </button>
                  </form>
                </Show>

                <div
                  class="lobby-door-grid"
                  role="radiogroup"
                  aria-label="公開範囲"
                >
                  {(
                    [
                      { id: "off", label: "オフ", vis: null },
                      { id: "private", label: "自分のみ", vis: "private" },
                      { id: "shared", label: "指定公開", vis: "shared" },
                      { id: "public", label: "全体公開", vis: "public" },
                    ] as const
                  ).map((opt) => (
                    <button
                      type="button"
                      role="radio"
                      class="lobby-door-btn"
                      aria-checked={currentDoor() === opt.id ? "true" : "false"}
                      data-door={opt.id}
                      data-testid={`door-${opt.id}`}
                      onClick={() => void selectDoor(opt.id)}
                    >
                      <PresenceRingDot
                        liveness="connected"
                        visibility={opt.vis}
                      />
                      <span>{opt.label}</span>
                    </button>
                  ))}
                </div>

                <Show when={currentDoor() === "shared"}>
                  <div
                    class="lobby-section"
                    data-testid="shared-audience-picker"
                  >
                    <span class="lobby-muted">公開先</span>
                    <div class="lobby-chip-wrap">
                      <For each={snapshot().orgs}>
                        {(org) => (
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={
                              sharedGroups().includes(org.usrId)
                                ? "true"
                                : "false"
                            }
                            data-testid={`audience-org-${org.handle}`}
                            onClick={() => void toggleSharedGroup(org.usrId)}
                          >
                            @{org.handle}
                          </button>
                        )}
                      </For>
                      <For each={snapshot().rooms}>
                        {(room) => (
                          <button
                            type="button"
                            class="lobby-chip"
                            data-active={
                              sharedGroups().includes(room.roomId)
                                ? "true"
                                : "false"
                            }
                            data-testid={`audience-room-${room.roomId}`}
                            onClick={() => void toggleSharedGroup(room.roomId)}
                          >
                            # {room.name}
                          </button>
                        )}
                      </For>
                    </div>
                  </div>
                </Show>

                <form
                  class="lobby-inline-row"
                  data-testid="presence-status-form"
                  onSubmit={(ev) => void submitPresenceText(ev)}
                >
                  <input
                    type="text"
                    class="lobby-input"
                    placeholder="いま何してる？"
                    aria-label="ステータスメッセージ"
                    data-testid="presence-status-input"
                    value={statusDraft()}
                    onInput={(ev) => {
                      setStatusEdited(true);
                      setStatusDraft(ev.currentTarget.value);
                    }}
                  />
                  <button
                    type="submit"
                    class="lobby-btn"
                    data-testid="presence-status-save"
                  >
                    更新
                  </button>
                </form>

                <div
                  class="lobby-exposure"
                  data-scope={presenceExposure().scope}
                  data-testid="presence-exposure"
                >
                  <div class="lobby-exposure-row">
                    <PresenceRingDot
                      liveness={myPresence() ? selfConnectionLiveness() : "off"}
                      visibility={myPresence()?.visibility ?? null}
                    />
                    <span class="lobby-exposure-text">
                      {presenceExposure().visibilityLabel}
                    </span>
                  </div>
                  <Show when={presenceExposure().contentLabel} keyed>
                    {(content) => (
                      <div class="lobby-exposure-meta">表示中: {content}</div>
                    )}
                  </Show>
                  <Show when={presenceExposure().publicPageLabel} keyed>
                    {(pageNote) => (
                      <div class="lobby-exposure-meta">{pageNote}</div>
                    )}
                  </Show>
                  <Show when={presenceExposure().hasPendingDraft}>
                    <div class="lobby-exposure-pending">
                      未保存の変更あり（「更新」で反映）
                    </div>
                  </Show>
                </div>

                <div
                  class="lobby-profile-moderation"
                  data-testid="self-blocked-users"
                >
                  <div class="lobby-inline-row">
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="self-terms-link"
                      onClick={() => openExternalLegal("/terms")}
                    >
                      利用規約
                    </button>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="self-privacy-link"
                      onClick={() => openExternalLegal("/privacy")}
                    >
                      プライバシー
                    </button>
                    <button
                      type="button"
                      class="lobby-btn lobby-btn-quiet"
                      data-testid="self-support-link"
                      onClick={() => openExternalLegal("/support")}
                    >
                      サポート
                    </button>
                  </div>
                  <Show when={(snapshot().blockedUsers ?? []).length > 0}>
                    <div data-testid="self-blocked-list">
                      <span class="lobby-exposure-meta">
                        ブロック中 ({(snapshot().blockedUsers ?? []).length})
                      </span>
                      <For each={snapshot().blockedUsers ?? []}>
                        {(bu) => (
                          <div
                            class="lobby-inline-row"
                            data-testid={`self-blocked-item-${bu.usrId}`}
                          >
                            <span>
                              {bu.displayName ??
                                (bu.handle ? `@${bu.handle}` : bu.usrId)}
                            </span>
                            <button
                              type="button"
                              class="lobby-btn lobby-btn-quiet"
                              data-testid={`self-unblock-${bu.usrId}`}
                              onClick={() =>
                                void props.bridge.send({
                                  cmd: "unblockUser",
                                  user: bu.usrId,
                                })
                              }
                            >
                              解除
                            </button>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </Show>
            </div>
          </div>
        </Show>
        </Show>
      </Show>

      <Show when={reportTarget()} keyed>
        {(target) => (
          <div
            class="lobby-modal-backdrop"
            data-testid="report-dialog"
            role="dialog"
            aria-modal="true"
            aria-label="通報"
            onKeyDown={(ev) => {
              if (ev.key === "Escape" && !isSubmittingReport()) {
                ev.stopPropagation();
                setReportTarget(null);
              }
            }}
          >
            <form class="lobby-onboarding-card" onSubmit={submitReport}>
              <h2 class="lobby-onboarding-heading">
                {target.kind === "message"
                  ? `メッセージを通報 (${target.senderLabel})`
                  : `ユーザーを通報 (${target.label})`}
              </h2>
              <select
                class="lobby-input"
                data-testid="report-reason-select"
                value={reportReason()}
                onChange={(ev) =>
                  setReportReason(
                    ev.currentTarget.value as
                      | "spam"
                      | "harassment"
                      | "hate_speech"
                      | "inappropriate"
                      | "illegal"
                      | "other",
                  )
                }
              >
                <option value="spam">スパム・宣伝</option>
                <option value="harassment">嫌がらせ・脅迫</option>
                <option value="hate_speech">差別・ヘイト表現</option>
                <option value="inappropriate">不適切なコンテンツ</option>
                <option value="illegal">違法行為・権利侵害</option>
                <option value="other">その他</option>
              </select>
              <textarea
                class="lobby-input"
                data-testid="report-detail-input"
                rows={3}
                maxlength={1000}
                placeholder="補足（任意）"
                value={reportDetail()}
                onInput={(ev) => setReportDetail(ev.currentTarget.value)}
              />
              <div class="lobby-inline-row">
                <button
                  type="submit"
                  class="lobby-btn lobby-btn-primary"
                  data-testid="report-submit-btn"
                  disabled={isSubmittingReport()}
                >
                  通報を送信
                </button>
                <button
                  type="button"
                  class="lobby-btn lobby-btn-quiet"
                  disabled={isSubmittingReport()}
                  onClick={() => {
                    if (!isSubmittingReport()) setReportTarget(null);
                  }}
                >
                  キャンセル
                </button>
              </div>
            </form>
          </div>
        )}
      </Show>

      <Show when={postReportBlockCandidate()} keyed>
        {(candidate) => (
          <div
            class="lobby-modal-backdrop"
            data-testid="post-report-block-dialog"
            role="dialog"
            aria-modal="true"
            aria-label="ブロック確認"
            onKeyDown={(ev) => {
              if (ev.key === "Escape") {
                ev.stopPropagation();
                setPostReportBlockCandidate(null);
              }
            }}
          >
            <div class="lobby-onboarding-card">
              <p>
                {candidate.label} をブロックしますか？メッセージ・DM・招待・在席表示を遮断します。
              </p>
              <div class="lobby-inline-row">
                <button
                  type="button"
                  class="lobby-btn lobby-btn-primary"
                  data-testid="post-report-block-confirm"
                  onClick={() =>
                    void triggerBlockUser(candidate.usrId, candidate.label)
                  }
                >
                  ブロックする
                </button>
                <button
                  type="button"
                  class="lobby-btn lobby-btn-quiet"
                  onClick={() => setPostReportBlockCandidate(null)}
                >
                  今はしない
                </button>
              </div>
            </div>
          </div>
        )}
      </Show>

      <footer
        class="lobby-down-edge"
        data-region="downEdge"
        data-testid="down-edge"
        inert={isModalProfileSheet() ? true : undefined}
      >
        <ThemeMenu
          theme={theme()}
          onSelect={(next) => void props.bridge.send({ cmd: "setTheme", theme: next })}
        />
      </footer>
    </div>
  );
}

export default LobbySurface;
