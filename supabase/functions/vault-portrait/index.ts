/**
 * Supabase Edge Function: vault-portrait
 *
 * Paragon Radios: a player pastes their Homecoming Vault character link and gets back the
 * character's name, level and portrait address, read from the page's public link-preview tags.
 * A browser cannot read the vault's pages itself (no cross-site permission), hence a server.
 *
 * Builds never come through here: they arrive by the vault's own send-to-Sidekick button, and
 * the vault's API keeps builds and costumes owner-only (plan paragon-radios, item 2).
 *
 * Request body:  { link: string }
 * Response:      { characterId, name, level, portraitUrl }   portraitUrl null when none rendered
 * Errors:        400 not_a_vault_link, 404 not_found, 429 rate_limited, 502 vault_unavailable
 *
 * Deploy with: supabase functions deploy vault-portrait
 */

import { createClient } from 'https://esm.sh/@supabase/supabase-js@2';
import { callerIp, gradeWindow, windowStart } from '../_shared/rate-window.ts';
import { parseVaultCharacterLink, readHead, readVaultPortrait } from '../_shared/vault-portrait.ts';

// One lookup per character a player adds, so this is far above honest use and still keeps the
// function from being anyone's open proxy onto the vault.
const PORTRAIT_RATE_LIMIT = 30;
const RATE_WINDOW_HOURS = 1;
const RATE_LIMIT_ACTION = 'vault-portrait';
const UPSTREAM_TIMEOUT_MS = 8000;

const corsHeaders = {
  'Access-Control-Allow-Origin': '*',
  'Access-Control-Allow-Headers': 'authorization, x-client-info, apikey, content-type',
};

function reply(status: number, body: unknown, extraHeaders: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { ...corsHeaders, 'Content-Type': 'application/json', ...extraHeaders },
  });
}

Deno.serve(async (req: Request) => {
  if (req.method === 'OPTIONS') return new Response('ok', { headers: corsHeaders });
  if (req.method !== 'POST') return reply(405, { error: 'POST only' });

  try {
    const body = await req.json().catch(() => null);
    const link = parseVaultCharacterLink(typeof body?.link === 'string' ? body.link : '');
    if (!link) {
      return reply(400, {
        error: 'That is not a Homecoming Vault character link.',
        code: 'not_a_vault_link',
      });
    }

    const supabase = createClient(
      Deno.env.get('SUPABASE_URL')!,
      Deno.env.get('SUPABASE_SERVICE_ROLE_KEY')!,
    );
    const ip = callerIp(req.headers);
    const since = windowStart(Date.now(), RATE_WINDOW_HOURS);
    const { count } = await supabase
      .from('rate_limits')
      .select('*', { count: 'exact', head: true })
      .eq('ip', ip)
      .eq('action', RATE_LIMIT_ACTION)
      .gte('created_at', since);
    const used = count ?? 0;
    if (used >= PORTRAIT_RATE_LIMIT) {
      const { data: oldest } = await supabase
        .from('rate_limits')
        .select('created_at')
        .eq('ip', ip)
        .eq('action', RATE_LIMIT_ACTION)
        .gte('created_at', since)
        .order('created_at', { ascending: true })
        .limit(1)
        .maybeSingle();
      const verdict = gradeWindow({
        used,
        limit: PORTRAIT_RATE_LIMIT,
        oldest: oldest?.created_at as string | null | undefined,
        now: Date.now(),
        windowHours: RATE_WINDOW_HOURS,
      });
      return reply(
        429,
        {
          error: 'Too many portrait lookups from this address. Please try again later.',
          code: 'rate_limited',
          retryAfterSeconds: verdict.retryAfterSeconds,
          resetAt: verdict.resetAt,
        },
        { 'Retry-After': String(verdict.retryAfterSeconds) },
      );
    }
    // Spent before the fetch: a slot recorded only on success is no limit.
    await supabase.from('rate_limits').insert({ ip, action: RATE_LIMIT_ACTION });

    const page = await fetch(link.pageUrl, {
      headers: { Accept: 'text/html', 'User-Agent': 'CoH-Sidekick portrait lookup' },
      redirect: 'manual',
      signal: AbortSignal.timeout(UPSTREAM_TIMEOUT_MS),
    });
    if (page.status === 404) return reply(404, { error: 'No public character at that link.', code: 'not_found' });
    if (!page.ok || !page.body) {
      await page.body?.cancel();
      console.error('vault-portrait upstream', page.status);
      return reply(502, { error: 'The vault did not answer.', code: 'vault_unavailable' });
    }

    const head = await readHead(page.body);
    const portrait = head ? readVaultPortrait(head) : null;
    if (!portrait) return reply(404, { error: 'No public character at that link.', code: 'not_found' });
    return reply(200, { characterId: link.characterId, ...portrait });
  } catch (err) {
    // Logged, not returned: an unexpected throw can carry upstream text.
    console.error('vault-portrait error', err);
    return reply(502, { error: 'The vault did not answer.', code: 'vault_unavailable' });
  }
});
