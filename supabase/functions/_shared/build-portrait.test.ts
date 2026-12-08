/**
 * Grades gradePortraitUrl: the vault's real addresses are stored, lookalike hosts
 * are refused, and a save that leaves the field out keeps what is there.
 */

import { describe, it, expect } from 'vitest';
import { gradePortraitUrl, PORTRAIT_PREFIX } from './build-portrait';

// Charnel's portrait, as the vault-portrait fixture has it.
const real =
  'https://images-costumes.homecomingservers.com/ba47dc28926b7d5d67215a25df65dd056359a0bd39aeec78e02e8dfe40a82e6a.png';

describe('gradePortraitUrl', () => {
  it('stores a real vault portrait address', () => {
    expect(gradePortraitUrl(real)).toEqual({ kind: 'set', url: real });
  });

  it('keeps the stored portrait when the field is left out', () => {
    // An older app never sends the field; its re-save must not wipe a portrait.
    expect(gradePortraitUrl(undefined)).toEqual({ kind: 'keep' });
  });

  it('clears on null or an empty string', () => {
    expect(gradePortraitUrl(null)).toEqual({ kind: 'set', url: null });
    expect(gradePortraitUrl('')).toEqual({ kind: 'set', url: null });
  });

  it('refuses any other host, including ones that read like the vault', () => {
    for (const url of [
      'https://evil.example/a.png',
      'https://images-costumes.homecomingservers.com.evil.example/a.png',
      'https://images-costumes.homecomingservers.com@evil.example/a.png',
      'https://images-costumes.homecomingservers.com:8443/a.png',
      'http://images-costumes.homecomingservers.com/a.png',
      '//images-costumes.homecomingservers.com/a.png',
      'https://hcvault.cityofheroes.dev/character/excelsior:abc',
      PORTRAIT_PREFIX,
    ]) {
      expect(gradePortraitUrl(url), url).toEqual({ kind: 'refused' });
    }
  });

  it('refuses whitespace, control characters, overlong text and non-strings', () => {
    for (const value of [
      `${real} `,
      `${real}\n`,
      `${PORTRAIT_PREFIX}a\u0000.png`,
      PORTRAIT_PREFIX + 'a'.repeat(600),
      42,
      { url: real },
      [real],
    ]) {
      expect(gradePortraitUrl(value)).toEqual({ kind: 'refused' });
    }
  });
});
