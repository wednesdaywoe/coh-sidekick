/**
 * Grades the vault portrait reader on a saved copy of a real character page's <head>
 * (Charnel, excelsior:F35TGG6QIH-P0bzlj), and the link check that keeps the function from
 * fetching anything but a vault character page.
 */

import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  HEAD_BYTE_LIMIT,
  parseVaultCharacterLink,
  readHead,
  readVaultPortrait,
} from './vault-portrait';

const charnelHead = readFileSync(new URL('./fixtures/vault-character-head.html', import.meta.url), 'utf8');
const CHARNEL_PAGE = 'https://hcvault.cityofheroes.dev/character/excelsior:F35TGG6QIH-P0bzlj';

function streamOf(chunks: string[]): ReadableStream<Uint8Array> {
  const encoder = new TextEncoder();
  let pulled = 0;
  return new ReadableStream({
    pull(controller) {
      if (pulled === chunks.length) return controller.close();
      controller.enqueue(encoder.encode(chunks[pulled++]));
    },
  });
}

describe('parseVaultCharacterLink', () => {
  it.each([
    CHARNEL_PAGE,
    `${CHARNEL_PAGE}/`,
    `${CHARNEL_PAGE}?tab=builds#powers`,
    '  hcvault.cityofheroes.dev/character/excelsior:F35TGG6QIH-P0bzlj  ',
    'http://hcvault.cityofheroes.dev/character/excelsior:F35TGG6QIH-P0bzlj',
  ])('accepts %s', (link) => {
    expect(parseVaultCharacterLink(link)).toEqual({
      characterId: 'excelsior:F35TGG6QIH-P0bzlj',
      pageUrl: CHARNEL_PAGE,
    });
  });

  it.each([
    'https://hcvault.cityofheroes.dev.example.com/character/excelsior:F35TGG6QIH-P0bzlj',
    'https://example.com/character/excelsior:F35TGG6QIH-P0bzlj',
    'https://hcvault.cityofheroes.dev:8443/character/excelsior:F35TGG6QIH-P0bzlj',
    'https://hcvault.cityofheroes.dev/build-export/excelsior/P0bzlj/download?buildNum=1',
    'https://hcvault.cityofheroes.dev/character/excelsior/1976650/costumes',
    'https://hcvault.cityofheroes.dev/character/excelsior:F35TGG6QIH-P0bzlj/../../admin',
    'javascript:alert(1)',
    'not a link',
    '',
  ])('refuses %s', (link) => {
    expect(parseVaultCharacterLink(link)).toBeNull();
  });
});

describe('readVaultPortrait', () => {
  it('reads Charnel from her real page head', () => {
    expect(readVaultPortrait(charnelHead)).toEqual({
      name: 'Charnel',
      level: 50,
      portraitUrl:
        'https://images-costumes.homecomingservers.com/ba47dc28926b7d5d67215a25df65dd056359a0bd39aeec78e02e8dfe40a82e6a.png',
    });
  });

  it('counts only a Homecoming costume image as a portrait', () => {
    const elsewhere = charnelHead.replace(
      /property="og:image" content="[^"]*"/,
      'property="og:image" content="https://hcvault.cityofheroes.dev/images/portrait/placeholder.png"',
    );
    expect(readVaultPortrait(elsewhere)?.portraitUrl).toBeNull();
    const plainHttp = charnelHead.replace('content="https://images-costumes', 'content="http://images-costumes');
    expect(readVaultPortrait(plainHttp)?.portraitUrl).toBeNull();
  });

  it('keeps a name the page escaped, and a dash inside it', () => {
    const head = '<meta content="O&#39;Brien - Ice-Cold - Level 7" property="og:title">';
    expect(readVaultPortrait(head)).toEqual({ name: "O'Brien - Ice-Cold", level: 7, portraitUrl: null });
  });

  it('describes no character on a page without one', () => {
    const notFound = '<head><title>Page Not Found</title><meta property="og:title" content="Page Not Found"></head>';
    expect(readVaultPortrait(notFound)).toBeNull();
  });
});

describe('readHead', () => {
  it('stops at </head> across chunk boundaries and never reads on', async () => {
    let pulls = 0;
    const encoder = new TextEncoder();
    const parts = ['<html><head><title>x</ti', 'tle></he', 'ad><body>', 'more body'];
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (pulls === parts.length) return controller.close();
        controller.enqueue(encoder.encode(parts[pulls++]));
      },
    });
    expect(await readHead(body)).toBe('<html><head><title>x</title></head>');
    expect(pulls).toBeLessThan(parts.length);
  });

  it('gives up on a head that never closes, without reading past the limit', async () => {
    const chunkBytes = 1024;
    let pulls = 0;
    const endless = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls++;
        controller.enqueue(new Uint8Array(chunkBytes).fill(120));
      },
    });
    expect(await readHead(endless)).toBeNull();
    expect(pulls * chunkBytes).toBeLessThanOrEqual(HEAD_BYTE_LIMIT + 2 * chunkBytes);
  });

  it('reads the saved page head whole', async () => {
    const head = await readHead(streamOf([charnelHead]));
    expect(head && readVaultPortrait(head)?.name).toBe('Charnel');
  });
});
