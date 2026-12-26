export type { Ask } from "../../../../packages/shared-types/Ask";
export type { How } from "../../../../packages/shared-types/How";
export type { Net } from "../../../../packages/shared-types/Net";
export type { Rules } from "../../../../packages/shared-types/Rules";
export type { Watching } from "../../../../packages/shared-types/Watching";
export type { Card } from "../../../../packages/shared-types/Card";
export type { FriendRating } from "../../../../packages/shared-types/FriendRating";
export type { Mine } from "../../../../packages/shared-types/Mine";
export type { Person } from "../../../../packages/shared-types/Person";
export type { TitleInfo } from "../../../../packages/shared-types/TitleInfo";
export type { Marks } from "../../../../packages/shared-types/Marks";
export type { Media } from "../../../../packages/shared-types/Media";
export type { MediaInfo } from "../../../../packages/shared-types/MediaInfo";
export type { Member } from "../../../../packages/shared-types/Member";
export type { Message } from "../../../../packages/shared-types/Message";
export type { Party } from "../../../../packages/shared-types/Party";
export type { Perms } from "../../../../packages/shared-types/Perms";
export type { Playback } from "../../../../packages/shared-types/Playback";
export type { Ready } from "../../../../packages/shared-types/Ready";
export type { Role } from "../../../../packages/shared-types/Role";
export type { Room } from "../../../../packages/shared-types/Room";
export type { RoomSummary } from "../../../../packages/shared-types/RoomSummary";
export type { SubMeta } from "../../../../packages/shared-types/SubMeta";
export type { User } from "../../../../packages/shared-types/User";
export type { WatchItem } from "../../../../packages/shared-types/WatchItem";
import type { Media } from "../../../../packages/shared-types/Media";
export interface HistoryItem { media: string; room: string; room_name: string; title: string; season: number | null; episode: number | null; duration: number; seconds: number; together: number; position: number; completed: boolean; last: number; first: number }
export interface Transfer { hash: string; media: string; title: string; name: string; size: number; done: number; speed: number; eta: number | null; status: "queued" | "active" | "waiting" | "paused" | "verifying" | "done" | "failed"; error: string | null; route: string; hold: string; rejected: number; kind: "stream" | "download"; dest: string }
export interface Share { id: string; room: string; name: string; stage: string; progress: number; error?: string }
export interface Conn { current: { fp: string; name: string; user: string; username: string; own: boolean; up: boolean; rtt: number | null; addr: string; other: boolean; two: boolean } | null; hosts: HostUsed[] }
export interface HostUsed { fp: string; name: string; username: string; own: boolean; addr: string | null; signed: boolean }
export interface Track { id: number; type: "video" | "audio" | "sub"; lang: string | null; title: string | null; codec: string | null; channels: string | null; selected: boolean; external: boolean }
export interface Cue { start: number; end: number; text: string; flag: string | null }
export interface Shelved { hash: string; media: Media; path: string; there: boolean; serve: boolean; position: number; completed: boolean; last: number; added: number; thumb: string | null }
