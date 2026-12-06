/**
 * Reads a Homecoming Vault character's name, level and portrait from the link-preview tags its
 * public page publishes (what Discord shows when the link is pasted). Paragon Radios only.
 *
 * Deliberately nothing more: the vault's API keeps builds and costumes owner-only, so this never
 * touches build files or the costume feed (plan paragon-radios, decided 2026-12-06). Pure, so
 * vitest grades it without the network; `vault-portrait/index.ts` does the fetch.
 */

export const VAULT_HOST = 'hcvault.cityofheroes.dev';
/** The only host whose image counts as a portrait. Anything else is a placeholder or a stranger. */
export const PORTRAIT_HOST = 'images-costumes.homecomingservers.com';
/** Enough for any page's <head>; a page that has not closed it by here is not one we know. */
export const HEAD_BYTE_LIMIT = 64 * 1024;

export interface VaultCharacterLink {
  /** `excelsior:F35TGG6QIH-P0bzlj`, as the vault spells it. */
  characterId: string;
  /** Rebuilt from the parts, never the caller's own string, so nothing else can be fetched. */
  pageUrl: string;
}

export interface VaultPortrait {
  name: string;
  level: number;
  /** null when the page shows no rendered costume. */
  portraitUrl: string | null;
}

/** A pasted vault character link, or null when it is anything else. */
export function parseVaultCharacterLink(text: string): VaultCharacterLink | null {
  let url: URL;
  try {
    const trimmed = text.trim();
    url = new URL(/^[a-z]+:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
  if (url.hostname !== VAULT_HOST || url.port !== '') return null;
  const match = /^\/character\/([a-z]+):([A-Za-z0-9_-]+)\/?$/.exec(url.pathname);
  if (!match) return null;
  const characterId = `${match[1]}:${match[2]}`;
  return { characterId, pageUrl: `https://${VAULT_HOST}/character/${characterId}` };
}

function decodeEntities(text: string): string {
  return text
    .replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(Number(code)))
    .replace(/&#x([0-9a-f]+);/gi, (_, code) => String.fromCodePoint(parseInt(code, 16)))
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');
}

/** `property`/`name` → `content` for every <meta> tag, attributes in either order. */
function metaTags(html: string): Map<string, string> {
  const tags = new Map<string, string>();
  for (const [tag] of html.matchAll(/<meta\b[^>]*>/gi)) {
    const attribute = (name: string) =>
      new RegExp(`\\b${name}\\s*=\\s*("([^"]*)"|'([^']*)')`, 'i').exec(tag);
    const key = attribute('property') ?? attribute('name');
    const content = attribute('content');
    if (!key || !content) continue;
    const keyText = (key[2] ?? key[3]).toLowerCase();
    if (!tags.has(keyText)) tags.set(keyText, decodeEntities(content[2] ?? content[3]));
  }
  return tags;
}

/** The character a page's <head> describes, or null when it describes none (a 404 page). */
export function readVaultPortrait(headHtml: string): VaultPortrait | null {
  const tags = metaTags(headHtml);
  const title = /^(.+) - Level (\d+)$/.exec(tags.get('og:title') ?? '');
  if (!title) return null;
  return { name: title[1], level: Number(title[2]), portraitUrl: portraitFrom(tags.get('og:image')) };
}

function portraitFrom(image: string | undefined): string | null {
  if (!image) return null;
  try {
    const url = new URL(image);
    return url.protocol === 'https:' && url.hostname === PORTRAIT_HOST ? url.href : null;
  } catch {
    return null;
  }
}

/**
 * The page up to and including `</head>`, then stops reading. null when the head does not
 * close within `limit` bytes. Cancels the stream either way, so the rest is never downloaded.
 */
export async function readHead(
  body: ReadableStream<Uint8Array>,
  limit = HEAD_BYTE_LIMIT,
): Promise<string | null> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let text = '';
  let bytes = 0;
  try {
    while (bytes < limit) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      text += decoder.decode(value, { stream: true });
      const end = text.search(/<\/head>/i);
      if (end >= 0) return text.slice(0, end + '</head>'.length);
    }
    return null;
  } finally {
    await reader.cancel().catch(() => {});
  }
}
