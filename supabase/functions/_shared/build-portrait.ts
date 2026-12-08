/**
 * What may be stored in `shared_builds.portrait_url` (plan build-portraits).
 *
 * A saved build's portrait is the address of a Homecoming Vault picture, drawn by
 * the vault and shown straight from its image server. Public build pages show it
 * to strangers, so the address decides where their browsers make a request: only
 * the vault's own image server is allowed, checked here at the write.
 */

import { PORTRAIT_HOST } from './vault-portrait.ts';

/** Every allowed address starts with this, slash included, so the host is fixed. */
export const PORTRAIT_PREFIX = `https://${PORTRAIT_HOST}/`;

/** Real ones are about 115 characters; this only stops a payload. */
const MAX_PORTRAIT_URL_LENGTH = 512;

/**
 * What a save asks for: `keep` leaves the column alone (the field was left out),
 * `set` writes the url or clears it with null, `refused` is a 400.
 */
export type PortraitGrade =
  | { kind: 'keep' }
  | { kind: 'set'; url: string | null }
  | { kind: 'refused' };

export function gradePortraitUrl(raw: unknown): PortraitGrade {
  if (raw === undefined) return { kind: 'keep' };
  if (raw === null || raw === '') return { kind: 'set', url: null };
  if (typeof raw !== 'string' || raw.length > MAX_PORTRAIT_URL_LENGTH) return { kind: 'refused' };
  // Whitespace and control characters: no real address has one.
  if (/[\s\x00-\x1f\x7f]/.test(raw)) return { kind: 'refused' };
  if (!raw.startsWith(PORTRAIT_PREFIX) || raw.length === PORTRAIT_PREFIX.length) {
    return { kind: 'refused' };
  }
  return { kind: 'set', url: raw };
}
