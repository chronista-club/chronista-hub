import type { CreoPersona } from "./persona/model";

/** Hub protocol 0.13.0 の reply の形（必要な項目だけ）。 */
export interface PinnedLink {
  label: string;
  url: string;
}

export interface Toggles {
  allowFollow: boolean;
  showPublicRooms: boolean;
  allowDirectContact: boolean;
  showPresence: boolean;
  showActivity: boolean;
}

export interface Room {
  roomId: string;
  name: string;
  orgUser: string | null;
  createdBy: string;
  createdAt: string;
  slug: string | null;
  isPublic: boolean;
  kind: string;
}

export interface ActivityItem {
  itemKey: string;
  kind: string;
  title: string;
  summary: string | null;
  url: string | null;
  publishedAt: string;
  appId: string;
}

export interface PresenceCard {
  kind: "human" | "vp-world" | "club-field" | string;
  id: string;
  owner: string;
  summary: Record<string, unknown>;
  liveness: "connected" | "grace" | string;
}

export interface FrontDoor {
  usrId: string;
  handle: string;
  displayName: string | null;
  canonicalPath: string;
  accountType: "user" | "organization" | string;
  bio: string | null;
  pinnedLinks: PinnedLink[];
  toggles: Toggles;
  followerCount: number;
  isFollowing: boolean | null;
  presence?: PresenceCard[];
  activity?: { items: ActivityItem[]; nextCursor: string | null };
  publicRooms?: Room[];
  /** 0.13.0: 持ち主の CreoPersona v1。未設定・団体は null。 */
  persona?: CreoPersona | null;
}

export interface Me {
  usrId: string;
  handle: string | null;
  displayName: string | null;
  canonicalPath: string | null;
  handleChangedAt: string | null;
  reservedHandle: { handle: string; expiresAt: string } | null;
}

export interface Publisher {
  usrId: string;
  handle: string;
  displayName: string | null;
  accountType: string;
  canonicalPath: string;
  role: "owner" | "admin" | "member" | null;
  publications: { slug: string; title: string | null; canonicalPath: string }[];
}

export interface PublicProfile {
  usrId: string;
  handle: string;
  displayName: string | null;
  accountType: string;
  canonicalPath: string;
  followedAt?: string;
}
