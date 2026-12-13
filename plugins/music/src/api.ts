import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, queryString } from "#flash/helpers";

export const ITUNES_API_BASE = "https://itunes.apple.com";
export const SPOTIFY_API_BASE = "https://api.spotify.com/v1";

export type MusicProvider = "apple" | "spotify";
export type MusicItemKind = "track" | "album" | "artist";

export interface MusicItem {
  readonly id: string;
  readonly provider: MusicProvider;
  readonly kind: MusicItemKind;
  readonly title: string;
  readonly artist: string;
  readonly album: string;
  readonly url: string;
  readonly artworkUrl?: string;
  readonly uri?: string;
  readonly durationMs?: number;
  readonly releaseDate?: string;
  readonly genre?: string;
  readonly explicit: boolean;
  readonly previewUrl?: string;
}

interface RawItunesResponse {
  readonly results?: readonly RawItunesResult[];
}

interface RawItunesResult {
  readonly wrapperType?: string;
  readonly kind?: string;
  readonly trackId?: number;
  readonly collectionId?: number;
  readonly artistId?: number;
  readonly trackName?: string;
  readonly collectionName?: string;
  readonly artistName?: string;
  readonly trackViewUrl?: string;
  readonly collectionViewUrl?: string;
  readonly artistLinkUrl?: string;
  readonly artworkUrl100?: string;
  readonly artworkUrl60?: string;
  readonly trackTimeMillis?: number;
  readonly releaseDate?: string;
  readonly primaryGenreName?: string;
  readonly trackExplicitness?: string;
  readonly collectionExplicitness?: string;
  readonly previewUrl?: string;
}

interface RawSpotifyImage {
  readonly url?: string;
  readonly width?: number | null;
}

interface RawSpotifyResponse {
  readonly tracks?: { readonly items?: readonly RawSpotifyTrack[] };
  readonly albums?: { readonly items?: readonly RawSpotifyAlbum[] };
  readonly artists?: { readonly items?: readonly RawSpotifyArtist[] };
}

interface RawSpotifyTrack {
  readonly id?: string;
  readonly name?: string;
  readonly uri?: string;
  readonly duration_ms?: number;
  readonly explicit?: boolean;
  readonly preview_url?: string | null;
  readonly external_urls?: { readonly spotify?: string };
  readonly artists?: readonly { readonly name?: string }[];
  readonly album?: {
    readonly name?: string;
    readonly release_date?: string;
    readonly images?: readonly RawSpotifyImage[];
  };
}

interface RawSpotifyAlbum {
  readonly id?: string;
  readonly name?: string;
  readonly uri?: string;
  readonly release_date?: string;
  readonly images?: readonly RawSpotifyImage[];
  readonly external_urls?: { readonly spotify?: string };
  readonly artists?: readonly { readonly name?: string }[];
}

interface RawSpotifyArtist {
  readonly id?: string;
  readonly name?: string;
  readonly uri?: string;
  readonly genres?: readonly string[];
  readonly images?: readonly RawSpotifyImage[];
  readonly external_urls?: { readonly spotify?: string };
}

export function normalizeCountry(raw: string | undefined): string {
  const clean = (raw ?? "").trim().toUpperCase();
  return /^[A-Z]{2}$/.test(clean) ? clean : "US";
}

export function cacheTag(text: string): string {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

function permittedArtwork(url: string | undefined, provider: MusicProvider): string | undefined {
  if (!url || !url.startsWith("https://")) return undefined;
  try {
    const host = new URL(url).hostname.toLowerCase();
    if (provider === "apple" && host.endsWith(".mzstatic.com")) {
      return url.replace(/\/100x100bb\./, "/300x300bb.").replace(/\/60x60bb\./, "/300x300bb.");
    }
    if (provider === "spotify" && host === "i.scdn.co") {
      return url;
    }
  } catch {
    return undefined;
  }
  return undefined;
}

function pickSpotifyImage(images: readonly RawSpotifyImage[] | undefined): string | undefined {
  if (!Array.isArray(images) || images.length === 0) return undefined;
  const preferred =
    images.find((img) => typeof img.width === "number" && img.width >= 200 && img.width <= 400 && img.url) ??
    images.find((img) => typeof img.url === "string" && img.url.startsWith("https://"));
  return permittedArtwork(preferred?.url, "spotify");
}

export async function searchAppleMusic(
  term: string,
  country: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<MusicItem[]> {
  const url = `${ITUNES_API_BASE}/search${queryString({
    term,
    country,
    media: "music",
    entity: "song,album,musicArtist",
    limit: 20,
  })}`;
  const response = await fetchWithTimeout(
    url,
    {
      method: "GET",
      headers: { Accept: "application/json" },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as RawItunesResponse;
  const raw = Array.isArray(body?.results) ? body.results : [];
  const items: MusicItem[] = [];

  for (let i = 0; i < raw.length; i += 1) {
    const entry = raw[i];
    if (!entry || typeof entry !== "object") {
      continue;
    }
    const artist = typeof entry.artistName === "string" ? entry.artistName : "Unknown Artist";
    const artworkUrl = permittedArtwork(entry.artworkUrl100 ?? entry.artworkUrl60, "apple");

    if (entry.wrapperType === "track" || entry.kind === "song") {
      const title = typeof entry.trackName === "string" ? entry.trackName : "";
      if (!title) continue;
      items.push({
        id: `apple:track:${entry.trackId ?? i}`,
        provider: "apple",
        kind: "track",
        title,
        artist,
        album: typeof entry.collectionName === "string" ? entry.collectionName : "",
        url:
          typeof entry.trackViewUrl === "string"
            ? entry.trackViewUrl
            : `https://music.apple.com/${country.toLowerCase()}/search?term=${encodeURIComponent(title)}`,
        artworkUrl,
        durationMs: typeof entry.trackTimeMillis === "number" ? entry.trackTimeMillis : undefined,
        releaseDate: typeof entry.releaseDate === "string" ? entry.releaseDate.slice(0, 10) : undefined,
        genre: typeof entry.primaryGenreName === "string" ? entry.primaryGenreName : undefined,
        explicit: entry.trackExplicitness === "explicit",
        previewUrl: typeof entry.previewUrl === "string" ? entry.previewUrl : undefined,
      });
    } else if (entry.wrapperType === "collection") {
      const title = typeof entry.collectionName === "string" ? entry.collectionName : "";
      if (!title) continue;
      items.push({
        id: `apple:album:${entry.collectionId ?? i}`,
        provider: "apple",
        kind: "album",
        title,
        artist,
        album: title,
        url:
          typeof entry.collectionViewUrl === "string"
            ? entry.collectionViewUrl
            : `https://music.apple.com/${country.toLowerCase()}/search?term=${encodeURIComponent(title)}`,
        artworkUrl,
        releaseDate: typeof entry.releaseDate === "string" ? entry.releaseDate.slice(0, 10) : undefined,
        genre: typeof entry.primaryGenreName === "string" ? entry.primaryGenreName : undefined,
        explicit: entry.collectionExplicitness === "explicit",
      });
    } else if (entry.wrapperType === "artist") {
      items.push({
        id: `apple:artist:${entry.artistId ?? i}`,
        provider: "apple",
        kind: "artist",
        title: artist,
        artist,
        album: "",
        url:
          typeof entry.artistLinkUrl === "string"
            ? entry.artistLinkUrl
            : `https://music.apple.com/${country.toLowerCase()}/search?term=${encodeURIComponent(artist)}`,
        artworkUrl,
        genre: typeof entry.primaryGenreName === "string" ? entry.primaryGenreName : undefined,
        explicit: false,
      });
    }
  }

  return items;
}

export async function searchSpotify(
  term: string,
  token: string,
  country: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<MusicItem[]> {
  const url = `${SPOTIFY_API_BASE}/search${queryString({
    q: term,
    type: "track,album,artist",
    market: country,
    limit: 8,
  })}`;
  const response = await fetchWithTimeout(
    url,
    {
      method: "GET",
      headers: {
        Authorization: `Bearer ${token}`,
        Accept: "application/json",
      },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as RawSpotifyResponse;
  const items: MusicItem[] = [];

  for (const track of body?.tracks?.items ?? []) {
    if (!track || typeof track.name !== "string") continue;
    const artists = (track.artists ?? [])
      .map((a) => (typeof a?.name === "string" ? a.name : ""))
      .filter(Boolean)
      .join(", ");
    items.push({
      id: `spotify:track:${track.id ?? track.name}`,
      provider: "spotify",
      kind: "track",
      title: track.name,
      artist: artists || "Unknown Artist",
      album: typeof track.album?.name === "string" ? track.album.name : "",
      url:
        typeof track.external_urls?.spotify === "string"
          ? track.external_urls.spotify
          : `https://open.spotify.com/search/${encodeURIComponent(track.name)}`,
      artworkUrl: pickSpotifyImage(track.album?.images),
      uri: typeof track.uri === "string" ? track.uri : undefined,
      durationMs: typeof track.duration_ms === "number" ? track.duration_ms : undefined,
      releaseDate: typeof track.album?.release_date === "string" ? track.album.release_date : undefined,
      explicit: track.explicit === true,
      previewUrl: typeof track.preview_url === "string" ? track.preview_url : undefined,
    });
  }

  for (const album of body?.albums?.items ?? []) {
    if (!album || typeof album.name !== "string") continue;
    const artists = (album.artists ?? [])
      .map((a) => (typeof a?.name === "string" ? a.name : ""))
      .filter(Boolean)
      .join(", ");
    items.push({
      id: `spotify:album:${album.id ?? album.name}`,
      provider: "spotify",
      kind: "album",
      title: album.name,
      artist: artists || "Unknown Artist",
      album: album.name,
      url:
        typeof album.external_urls?.spotify === "string"
          ? album.external_urls.spotify
          : `https://open.spotify.com/search/${encodeURIComponent(album.name)}`,
      artworkUrl: pickSpotifyImage(album.images),
      uri: typeof album.uri === "string" ? album.uri : undefined,
      releaseDate: typeof album.release_date === "string" ? album.release_date : undefined,
      explicit: false,
    });
  }

  for (const artist of body?.artists?.items ?? []) {
    if (!artist || typeof artist.name !== "string") continue;
    items.push({
      id: `spotify:artist:${artist.id ?? artist.name}`,
      provider: "spotify",
      kind: "artist",
      title: artist.name,
      artist: artist.name,
      album: "",
      url:
        typeof artist.external_urls?.spotify === "string"
          ? artist.external_urls.spotify
          : `https://open.spotify.com/search/${encodeURIComponent(artist.name)}`,
      artworkUrl: pickSpotifyImage(artist.images),
      uri: typeof artist.uri === "string" ? artist.uri : undefined,
      genre: Array.isArray(artist.genres) && typeof artist.genres[0] === "string" ? artist.genres[0] : undefined,
      explicit: false,
    });
  }

  return items;
}
