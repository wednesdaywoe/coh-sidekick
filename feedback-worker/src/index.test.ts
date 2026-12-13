/// <reference types="node" />
/**
 * SECURITY_AUDIT.md F12 — what it costs to be admitted to the mail relay.
 *
 * The refusal paths are graded against the real handler rather than by reading
 * the source, because none of them reaches Resend: a 403, a 429, a 503 and a
 * 413 all return before the outbound `fetch`. Only the success case needs a
 * stub, and what it is there to show is the ordering — that the limiter is
 * consulted before any mail is spent.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { generateKeyPairSync, sign as edSign, type KeyObject } from 'node:crypto';
import worker, { isOriginAllowed, isBlockedUser, MAX_BODY_BYTES, feedbackRow } from './index';
import { decide, dayOf, untilReset, capsFrom, DEFAULT_CAPS, type Ledger } from './budget';

const GOOD = 'https://coh-sidekick.com';

/** A limiter that says yes, and remembers what it was keyed on. */
function limiter(success = true) {
  const keys: string[] = [];
  return {
    keys,
    binding: {
      limit: async ({ key }: { key: string }) => {
        keys.push(key);
        return { success };
      },
    },
  };
}

/**
 * A stand-in for the Durable Object namespace that runs the REAL `decide` over
 * an in-memory ledger. It grades the wiring and the rules together; `decide` is
 * also graded on its own below. What it deliberately does NOT model is the one
 * property the object exists for — that two callers cannot interleave — because
 * nothing in a single-threaded test can, and claiming otherwise would be the
 * kind of green that means nothing.
 */
function budget(now = () => Date.now()) {
  // Keyed by object id rather than a single shared ledger, and that detail is
  // load-bearing: `spend` calls `idFromName('budget')`, a CONSTANT, which is
  // the whole reason the global counter is global. A fake that ignored the id
  // would keep one ledger no matter what the worker asked for, so keying the
  // object on the caller's address — which turns the budget into a second
  // per-address cap and removes the bound entirely — would still have gone
  // green. It does not now.
  const ledgers = new Map<string, Ledger | undefined>();
  const calls: string[] = [];
  const namespace = {
    idFromName: (name: string) => name,
    get: (id: string) => ({
      fetch: async (url: string) => {
        const params = new URL(url).searchParams;
        const ip = params.get('ip') ?? 'unknown';
        calls.push(ip);
        // The caps are read off the REQUEST, exactly as the real object does.
        // A fake that used its own copy would pass a worker that stopped
        // sending them -- and the worker sends them because a running Durable
        // Object keeps the env it was built with, which is a production
        // measurement rather than a theory.
        const caps = { global: Number(params.get('global')), perIp: Number(params.get('perIp')) };
        const result = decide(ledgers.get(id), ip, now(), caps);
        ledgers.set(id, result.ledger);
        return new Response(JSON.stringify(result.verdict));
      },
    }),
  };
  return { calls, namespace, ids: () => [...ledgers.keys()], ledgerNow: () => ledgers.get('budget') };
}

/**
 * `null` means "this binding did not deploy", NOT `undefined` — because an
 * explicit `undefined` argument takes the default parameter, so the one test
 * that needs the budget absent was silently getting a working one and passing
 * for the wrong reason. It was caught by the test going red on the first run;
 * a default that is a no-op rather than a live object would have gone green.
 */
const envWith = (
  binding: unknown,
  budgetNamespace: unknown = budget().namespace,
  caps = DEFAULT_CAPS,
) => ({
  RESEND_API_KEY: 'test-key',
  FEEDBACK_EMAIL: 'test@example.com',
  FEEDBACK_RATE_LIMIT: binding,
  FEEDBACK_BUDGET: budgetNamespace ?? undefined,
  FEEDBACK_DAILY_BUDGET: String(caps.global),
  FEEDBACK_DAILY_PER_IP: String(caps.perIp),
}) as never;

const post = (init: RequestInit & { origin?: string | null; ip?: string } = {}) => {
  const headers = new Headers(init.headers);
  if (init.origin !== null) headers.set('Origin', init.origin ?? GOOD);
  headers.set('CF-Connecting-IP', init.ip ?? '203.0.113.9');
  return new Request('https://feedback.example/', {
    method: 'POST',
    headers,
    body: init.body ?? JSON.stringify({ type: 'bug', description: 'it broke', userAgent: 'x', timestamp: 'now' }),
  });
};

describe('isOriginAllowed', () => {
  it('admits the three origins that are ours', () => {
    expect(isOriginAllowed('https://coh-sidekick.com')).toBe(true);
    expect(isOriginAllowed('https://next.coh-sidekick.com')).toBe(true);
    expect(isOriginAllowed('https://wednesdaywoe.github.io')).toBe(true);
    expect(isOriginAllowed('http://localhost:3000')).toBe(true);
  });

  it('refuses a host that merely starts with one of them', () => {
    // The bypass this replaced. An Origin has no path, so a prefix match is a
    // suffix wildcard on the host, and every one of these passed it.
    expect(isOriginAllowed('https://coh-sidekick.com.evil.test')).toBe(false);
    expect(isOriginAllowed('https://next.coh-sidekick.com.evil.test')).toBe(false);
    expect(isOriginAllowed('https://evil.coh-sidekick.com')).toBe(false);
    expect(isOriginAllowed('https://coh-sidekick.com.attacker.io')).toBe(false);
    expect(isOriginAllowed('http://localhost:3000.evil.test')).toBe(false);
  });

  it('refuses an absent Origin, which is what a native client sends', () => {
    expect(isOriginAllowed(null)).toBe(false);
    expect(isOriginAllowed('')).toBe(false);
  });
});

describe('the feedback worker refuses before it spends mail (F12)', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200 })));
  });
  afterEach(() => vi.unstubAllGlobals());

  it('turns away a page on a host that only looks like ours', async () => {
    const res = await worker.fetch(post({ origin: 'https://coh-sidekick.com.evil.test' }), envWith(limiter().binding));
    expect(res.status).toBe(403);
    expect(globalThis.fetch).not.toHaveBeenCalled();
  });

  it('does not echo an origin it refused back as Allow-Origin', async () => {
    const res = await worker.fetch(post({ origin: 'https://coh-sidekick.com.evil.test' }), envWith(limiter().binding));
    expect(res.headers.get('Access-Control-Allow-Origin')).not.toContain('evil.test');
  });

  it('refuses rather than relays when the limiter did not deploy', async () => {
    // Fails closed, like the desktop arm: a missing binding must not read as
    // "no limit configured".
    const res = await worker.fetch(post(), envWith(undefined));
    expect(res.status).toBe(503);
    expect(globalThis.fetch).not.toHaveBeenCalled();
  });

  it('refuses over the limit, and says for how long', async () => {
    const res = await worker.fetch(post(), envWith(limiter(false).binding));
    expect(res.status).toBe(429);
    expect(res.headers.get('Retry-After')).toBe('60');
    expect(globalThis.fetch).not.toHaveBeenCalled();
  });

  it('keys the limit on the edge address, not on the payload account id', async () => {
    // `userId` is the client's own unverified claim; keying on it would let
    // the sender choose their own bucket.
    const lim = limiter();
    await worker.fetch(
      post({ ip: '198.51.100.7', body: JSON.stringify({ type: 'bug', description: 'x', userId: 'pick-me', userAgent: 'x', timestamp: 'now' }) }),
      envWith(lim.binding),
    );
    expect(lim.keys).toEqual(['198.51.100.7']);
  });

  it('refuses an oversized body on its declared length, before reading it', async () => {
    const res = await worker.fetch(
      post({ headers: { 'Content-Length': String(MAX_BODY_BYTES + 1) } }),
      envWith(limiter().binding),
    );
    expect(res.status).toBe(413);
  });

  it('refuses an oversized body that declared no length at all', async () => {
    const res = await worker.fetch(
      post({ body: JSON.stringify({ type: 'bug', description: 'x'.repeat(MAX_BODY_BYTES + 10), userAgent: 'x', timestamp: 'now' }) }),
      envWith(limiter().binding),
    );
    expect(res.status).toBe(413);
  });

  it('consults the limiter before it sends anything', async () => {
    const lim = limiter();
    const res = await worker.fetch(post(), envWith(lim.binding));
    expect(res.status).toBe(200);
    expect(lim.keys).toHaveLength(1);
    expect(globalThis.fetch).toHaveBeenCalledOnce();
    expect(vi.mocked(globalThis.fetch).mock.calls[0][0]).toBe('https://api.resend.com/emails');
  });
});

/**
 * R78, which F12's 2026-09-22 pass closed by reading `buildEmailHtml` and
 * seeing `escapeHtml` on the string fields. Re-measured 2026-09-23 by driving
 * the real handler and reading what reached Resend: the three build-context
 * numbers went out raw, which is the exact field class R78 was filed on. The
 * hole was in the signature, not in the table — `escapeHtml(str: string)` is
 * not something you call on a field typed `number`, so nobody did. Grading the
 * rendered HTML rather than the source is the point of these three.
 */
describe('nothing the sender chose reaches the email unescaped (R78)', () => {
  /** Drives the handler with a hostile payload and hands back the email HTML. */
  async function render(buildContext: unknown): Promise<string> {
    let html = '';
    vi.stubGlobal('fetch', vi.fn(async (_url: unknown, init: RequestInit) => {
      html = JSON.parse(String(init.body)).html;
      return new Response('{}', { status: 200 });
    }));
    const res = await worker.fetch(
      post({ body: JSON.stringify({ type: 'bug', description: 'it broke', userAgent: 'x', timestamp: 'now', buildContext }) }),
      envWith(limiter().binding),
    );
    expect(res.status).toBe(200);
    return html;
  }

  const ctx = (over: Record<string, unknown>) => ({
    archetype: 'Blaster', primary: 'Fire', secondary: 'Devices',
    pools: [], epicPool: null, level: 50, powerCount: 24, slotCount: 67, ...over,
  });

  it('escapes the build-context numbers, which are strings if the sender says so', async () => {
    const html = await render(ctx({
      level: '<img src=x onerror=alert(1)>',
      powerCount: '<script>PWN</script>',
      slotCount: '"><b>SLOT</b>',
    }));
    expect(html).not.toContain('<img src=x');
    expect(html).not.toContain('<script>PWN');
    expect(html).not.toContain('<b>SLOT</b>');
    expect(html).toContain('&lt;img src=x onerror=alert(1)&gt;');
  });

  it('escapes a pool name, and survives `pools` not being an array', async () => {
    expect(await render(ctx({ pools: ['<u>POOL</u>'] }))).toContain('&lt;u&gt;POOL&lt;/u&gt;');
    // `.length` on a string is a number and `.map` is not a function: this threw
    // before, taking out a request the limiter had already been charged for.
    expect(await render(ctx({ pools: 'Flight' }))).toContain('None');
  });

  it('renders rather than throws when a field the interface calls a string is null', async () => {
    const html = await render(ctx({ archetype: null, epicPool: undefined }));
    expect(html).toContain('Build Context');
  });
});


/**
 * SECURITY_AUDIT.md F12 — the daily budget, which is the clause the rate-limit
 * binding could not close.
 *
 * The row's own words for why: "A configured limit is not a measurement of a
 * limit." A `[[ratelimits]]` binding admitted 19 of 30 against a configured 3,
 * because Cloudflare's counters are per-location and approximate. Everything
 * below grades a number that is exact by construction, and the reason it can be
 * exact is the one thing these tests cannot show — a single Durable Object
 * instance serialising every caller. What they CAN show is that the rules are
 * right and that nothing reaches Resend without being charged.
 */
describe('the daily budget is a bound and not a target (F12)', () => {
  const day = (d: string) => Date.parse(`${d}T12:00:00.000Z`);

  it('rolls the counters on the UTC day and not before', () => {
    expect(dayOf(Date.parse('2026-09-23T23:59:59.999Z'))).toBe('2026-09-23');
    expect(dayOf(Date.parse('2026-09-24T00:00:00.000Z'))).toBe('2026-09-24');
  });

  it('reports the seconds to the next reset, for Retry-After', () => {
    expect(untilReset(Date.parse('2026-09-23T23:59:00.000Z'))).toBe(60);
    expect(untilReset(Date.parse('2026-09-23T00:00:00.000Z'))).toBe(86_400);
  });

  it('refuses the caller at their own cap without touching the global count', () => {
    // The per-address cap is what stops one caller emptying the shared budget,
    // so a refusal from it must not spend the thing it is protecting.
    const caps = { global: 100, perIp: 2 };
    let ledger: Ledger | undefined;
    for (let i = 0; i < 3; i += 1) ledger = decide(ledger, '198.51.100.7', day('2026-09-23'), caps).ledger;
    expect(ledger!.perIp['198.51.100.7']).toBe(2);
    expect(ledger!.global).toBe(2);
  });

  it('refuses everybody once the day is spent, whoever is asking', () => {
    const caps = { global: 2, perIp: 10 };
    let ledger: Ledger | undefined;
    ledger = decide(ledger, 'a', day('2026-09-23'), caps).ledger;
    ledger = decide(ledger, 'b', day('2026-09-23'), caps).ledger;
    const third = decide(ledger, 'c', day('2026-09-23'), caps);
    expect(third.verdict).toMatchObject({ ok: false, refused: 'global' });
    // And a refused submission is not charged: 'c' has no key, because only an
    // admitted one writes one. That is what bounds the map's growth.
    expect(third.ledger.global).toBe(2);
    expect(third.ledger.perIp).not.toHaveProperty('c');
  });

  it('starts the count again on the next UTC day', () => {
    const caps = { global: 1, perIp: 1 };
    const spent = decide(undefined, 'a', day('2026-09-23'), caps).ledger;
    expect(decide(spent, 'a', day('2026-09-23'), caps).verdict.ok).toBe(false);
    const tomorrow = decide(spent, 'a', day('2026-09-24'), caps);
    expect(tomorrow.verdict.ok).toBe(true);
    expect(tomorrow.ledger).toMatchObject({ day: '2026-09-24', global: 1 });
  });

  it('does not carry yesterday`s per-address counts into today', () => {
    // A stale ledger is a DIFFERENT ledger, not a smaller one. Reading
    // yesterday's map today would refuse a caller for something they did
    // before the reset they were told to wait for.
    const caps = { global: 10, perIp: 1 };
    const spent = decide(undefined, 'a', day('2026-09-23'), caps).ledger;
    expect(decide(spent, 'a', day('2026-09-24'), caps).ledger.perIp).toEqual({ a: 1 });
  });
});

describe('nothing reaches Resend without being charged (F12)', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200 })));
  });
  afterEach(() => vi.unstubAllGlobals());

  it('refuses rather than relays when the budget did not deploy', async () => {
    const res = await worker.fetch(post(), envWith(limiter().binding, null));
    expect(res.status).toBe(503);
    expect(globalThis.fetch).not.toHaveBeenCalled();
  });

  it('asks one object for everybody, which is what makes the global count global', async () => {
    const b = budget();
    const env = envWith(limiter().binding, b.namespace);
    await worker.fetch(post({ ip: '203.0.113.1' }), env);
    await worker.fetch(post({ ip: '203.0.113.2' }), env);
    expect(b.ids()).toEqual(['budget']);
  });

  it('charges the budget on the edge address, like the limiter', async () => {
    const b = budget();
    await worker.fetch(post({ ip: '198.51.100.7' }), envWith(limiter().binding, b.namespace));
    expect(b.calls).toEqual(['198.51.100.7']);
  });

  it('turns the caller away at their own cap, and says when to come back', async () => {
    const b = budget();
    const env = envWith(limiter().binding, b.namespace, { global: 100, perIp: 1 });
    expect((await worker.fetch(post(), env)).status).toBe(200);
    const res = await worker.fetch(post(), env);
    expect(res.status).toBe(429);
    expect(Number(res.headers.get('Retry-After'))).toBeGreaterThan(0);
    expect(await res.json()).toMatchObject({ error: expect.stringContaining('a lot of feedback') });
    expect(globalThis.fetch).toHaveBeenCalledOnce();
  });

  it('turns everybody away once the day is spent, and says so differently', async () => {
    // The two messages differ because the remedies do. A caller over their own
    // cap did this; a caller meeting the global one did not.
    const b = budget();
    const env = envWith(limiter().binding, b.namespace, { global: 1, perIp: 10 });
    expect((await worker.fetch(post({ ip: '203.0.113.1' }), env)).status).toBe(200);
    const res = await worker.fetch(post({ ip: '203.0.113.2' }), env);
    expect(res.status).toBe(429);
    expect(await res.json()).toMatchObject({ error: expect.stringContaining('daily limit') });
    expect(globalThis.fetch).toHaveBeenCalledOnce();
  });

  it('spends no budget on a request that was never going to be mail', async () => {
    // The ordering this exists for: charged at the send, not at the door. A
    // budget charged before validation is drainable with bodies that 400,
    // which turns a bound on spend into an outage for everyone else.
    const b = budget();
    const res = await worker.fetch(
      post({ body: JSON.stringify({ type: 'bug', userAgent: 'x', timestamp: 'now' }) }),
      envWith(limiter().binding, b.namespace),
    );
    expect(res.status).toBe(400);
    expect(b.calls).toEqual([]);
    expect(b.ledgerNow()).toBeUndefined();
  });

  it('spends no budget on a body that was refused for its size', async () => {
    const b = budget();
    const res = await worker.fetch(
      post({ headers: { 'Content-Length': String(MAX_BODY_BYTES + 1) } }),
      envWith(limiter().binding, b.namespace),
    );
    expect(res.status).toBe(413);
    expect(b.calls).toEqual([]);
  });
});


/**
 * The caps reach the object with the request — SECURITY_AUDIT.md F12.
 *
 * Measured against production on 2026-09-23 and not guessed: two deploys in a
 * row, each changing a `[vars]` cap, and each probe was answered by the
 * PREVIOUS deploy's value. A Durable Object is constructed once and then
 * lives, so an env read inside it is the env it was born with. The caps are
 * read in the worker, per request, and travel in the URL.
 */
describe('a cap change takes effect without waiting for an eviction (F12)', () => {
  beforeEach(() => vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200 }))));
  afterEach(() => vi.unstubAllGlobals());

  it('sends both caps to the object', async () => {
    const seen: string[] = [];
    const namespace = {
      idFromName: (n: string) => n,
      get: () => ({
        fetch: async (url: string) => {
          seen.push(url);
          return new Response(JSON.stringify({ ok: true, refused: null, resetIn: 1 }));
        },
      }),
    };
    await worker.fetch(post(), envWith(limiter().binding, namespace, { global: 7, perIp: 3 }));
    expect(seen).toHaveLength(1);
    const params = new URL(seen[0]).searchParams;
    expect(params.get('global')).toBe('7');
    expect(params.get('perIp')).toBe('3');
  });

  it('reads a var that is absent as the default and one that is nonsense as an error', () => {
    // Falling back on absence is a default; falling back on garbage is a cap
    // silently ceasing to be the cap somebody set.
    expect(capsFrom({})).toEqual(DEFAULT_CAPS);
    expect(capsFrom({ FEEDBACK_DAILY_BUDGET: '5' }).global).toBe(5);
    expect(capsFrom({ FEEDBACK_DAILY_BUDGET: '0' }).global).toBe(0);
    expect(() => capsFrom({ FEEDBACK_DAILY_PER_IP: 'lots' })).toThrow(/non-negative integer/);
    expect(() => capsFrom({ FEEDBACK_DAILY_PER_IP: '-1' })).toThrow(/non-negative integer/);
    expect(() => capsFrom({ FEEDBACK_DAILY_PER_IP: '2.5' })).toThrow(/non-negative integer/);
  });

  it('refuses everything at a cap of zero, which is what the production probe set', async () => {
    const b = budget();
    const res = await worker.fetch(post(), envWith(limiter().binding, b.namespace, { global: 80, perIp: 0 }));
    expect(res.status).toBe(429);
    expect(globalThis.fetch).not.toHaveBeenCalled();
  });
});

describe('a blocked account is told so', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200 })));
  });
  afterEach(() => vi.unstubAllGlobals());

  const BLOCKED = '0f8fad5b-d9cb-469f-a165-70867728950e';
  const body = (userId?: string) =>
    JSON.stringify({ type: 'bug', description: 'it broke', userId, userAgent: 'x', timestamp: 'now' });

  it('refuses with a message, sends no mail and spends no budget', async () => {
    const b = budget();
    const env = { ...(envWith(limiter().binding, b.namespace) as object), BLOCKED_USER_IDS: BLOCKED } as never;
    const res = await worker.fetch(post({ body: body(BLOCKED) }), env);
    expect(res.status).toBe(403);
    expect(await res.json()).toEqual({ error: 'Feedback from this account has been turned off.', blocked: true });
    expect(globalThis.fetch).not.toHaveBeenCalled();
    expect(b.calls).toEqual([]);
  });

  it('still relays everyone else', async () => {
    const env = { ...(envWith(limiter().binding) as object), BLOCKED_USER_IDS: BLOCKED } as never;
    const res = await worker.fetch(post({ body: body('someone-else') }), env);
    expect(res.status).toBe(200);
    expect(globalThis.fetch).toHaveBeenCalledOnce();
  });

  it('reads a list, ignores case and blocks no one when unset', () => {
    const env = { BLOCKED_USER_IDS: ` other-id,\n${BLOCKED.toUpperCase()} ` } as never;
    expect(isBlockedUser(BLOCKED, env)).toBe(true);
    expect(isBlockedUser('other-id', env)).toBe(true);
    expect(isBlockedUser('nobody', env)).toBe(false);
    expect(isBlockedUser(undefined, env)).toBe(false);
    expect(isBlockedUser(BLOCKED, {} as never)).toBe(false);
  });
});

/**
 * feedback-intake — the row, so a session can pull the report as its brief.
 *
 * The insert is best effort beside the email, which is the channel that has
 * always existed. These grade the two things that matter about that: that the
 * row is mapped onto the table's columns (and the two guards that keep a bad
 * field from losing the whole row), and that a failure — or a hang — never
 * stops the mail.
 */
describe('feedbackRow maps the payload onto the table', () => {
  it('maps the fields and leaves out userAgent and timestamp', () => {
    const row = feedbackRow({
      type: 'bug',
      description: 'it broke',
      globalName: 'alice',
      userId: '0f8fad5b-d9cb-469f-a165-70867728950e',
      userName: 'Alice',
      buildContext: {
        archetype: 'Blaster', level: 50, primary: 'Fire', secondary: 'Devices',
        pools: [], epicPool: null, powerCount: 24, slotCount: 67,
      },
      diagnostics: { app: { version: '1.0' } },
      buildSnapshot: '{"build":{}}',
      userAgent: 'ua',
      timestamp: 'ts',
    });
    expect(row).toMatchObject({
      type: 'bug',
      description: 'it broke',
      global_name: 'alice',
      account_id: '0f8fad5b-d9cb-469f-a165-70867728950e',
      user_name: 'Alice',
      build_snapshot: '{"build":{}}',
    });
    expect(row.build_context).toMatchObject({ archetype: 'Blaster' });
    expect(row.diagnostics).toMatchObject({ app: { version: '1.0' } });
    // diagnostics.env.userAgent carries the UA and created_at the time, so
    // neither is a column of its own.
    expect(row).not.toHaveProperty('userAgent');
    expect(row).not.toHaveProperty('timestamp');
  });

  it('sets account_id only for a real UUID', () => {
    const uuid = '0f8fad5b-d9cb-469f-a165-70867728950e';
    // The column is typed uuid; a sender-chosen string would fail the insert
    // and take the row with it, so anything that is not a UUID is nulled.
    expect(feedbackRow({ type: 'bug', description: 'x', userId: 'pick-me', userAgent: 'ua', timestamp: 'ts' }).account_id).toBeNull();
    expect(feedbackRow({ type: 'bug', description: 'x', userId: uuid, userAgent: 'ua', timestamp: 'ts' }).account_id).toBe(uuid);
    expect(feedbackRow({ type: 'bug', description: 'x', userAgent: 'ua', timestamp: 'ts' }).account_id).toBeNull();
  });

  it('drops a snapshot over the column byte cap rather than lose the row', () => {
    // 600k two-byte chars: under the body's character cap, over the column's
    // 1 MiB byte cap. The snapshot is the cost, not the report.
    const big = 'é'.repeat(600_000);
    const row = feedbackRow({ type: 'bug', description: 'x', buildSnapshot: big, userAgent: 'ua', timestamp: 'ts' });
    expect(row.build_snapshot).toBeUndefined();
    expect(row.description).toBe('x');
  });
});

describe('the Worker records each admitted submission in Supabase', () => {
  const SUPA_URL = 'https://test.supabase.co';
  const SUPA_KEY = 'test-service-key';
  const withSupabase = (binding: unknown) =>
    ({ ...(envWith(binding) as object), SUPABASE_URL: SUPA_URL, SUPABASE_SERVICE_ROLE_KEY: SUPA_KEY }) as never;

  /** Stubs fetch, routing the Supabase insert and the Resend mail apart. */
  function routeFetch(supa: Response | (() => Promise<Response>) = new Response('', { status: 201 })) {
    const calls: { url: string; init: RequestInit }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (url: unknown, init: RequestInit) => {
      calls.push({ url: String(url), init });
      if (String(url).includes('/rest/v1/feedback')) {
        return typeof supa === 'function' ? await supa() : supa;
      }
      return new Response('{}', { status: 200 });
    }));
    return calls;
  }

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('inserts the row before the email, with the service key', async () => {
    const calls = routeFetch();
    const res = await worker.fetch(post(), withSupabase(limiter().binding));
    expect(res.status).toBe(200);
    expect(calls).toHaveLength(2);
    const [insert, mail] = calls;
    expect(insert.url).toBe(`${SUPA_URL}/rest/v1/feedback`);
    const headers = insert.init.headers as Record<string, string>;
    expect(headers.apikey).toBe(SUPA_KEY);
    expect(headers.Authorization).toBe(`Bearer ${SUPA_KEY}`);
    expect(JSON.parse(String(insert.init.body))).toMatchObject({ type: 'bug', description: 'it broke' });
    expect(mail.url).toBe('https://api.resend.com/emails');
  });

  it('skips the insert when the Supabase config is absent', async () => {
    // The state before the secrets are set: the email path is the only one.
    const calls = routeFetch();
    const res = await worker.fetch(post(), envWith(limiter().binding));
    expect(res.status).toBe(200);
    expect(calls.map((c) => c.url)).toEqual(['https://api.resend.com/emails']);
  });

  it('sends the mail anyway when the insert fails', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    const calls = routeFetch(new Response('boom', { status: 500 }));
    const res = await worker.fetch(post(), withSupabase(limiter().binding));
    expect(res.status).toBe(200);
    expect(calls.map((c) => c.url)).toEqual([`${SUPA_URL}/rest/v1/feedback`, 'https://api.resend.com/emails']);
    // The failure is logged, not swallowed.
    expect(err).toHaveBeenCalled();
    expect(String(err.mock.calls[0]?.[0])).toContain('feedback insert failed');
  });

  it('sends the mail anyway when the insert throws', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    const calls = routeFetch(() => Promise.reject(new Error('network')));
    const res = await worker.fetch(post(), withSupabase(limiter().binding));
    expect(res.status).toBe(200);
    expect(calls).toHaveLength(2);
    expect(String(err.mock.calls[0]?.[0])).toContain('feedback insert failed');
  });
});

/**
 * discord-intake — the arm that turns interactions into the same rows the
 * form does. The signatures here are made with node:crypto, an implementation
 * independent of the tweetnacl the Worker verifies with, so a green run grades
 * interoperability and not one library agreeing with itself.
 */
describe('the Discord arm', () => {
  const { publicKey: testPub, privateKey: testPriv } = generateKeyPairSync('ed25519');
  const PUB_HEX = Buffer.from(
    (testPub.export({ format: 'jwk' }) as { x?: string }).x ?? '',
    'base64url',
  ).toString('hex');
  const { privateKey: otherPriv } = generateKeyPairSync('ed25519');

  const sign = (raw: string, priv: KeyObject, timestamp = String(Math.floor(Date.now() / 1000))) => ({
    'x-signature-timestamp': timestamp,
    'x-signature-ed25519': Buffer.from(edSign(null, Buffer.from(timestamp + raw), priv)).toString('hex'),
  });

  const discordPost = (body: unknown, opts: { priv?: KeyObject; timestamp?: string; stripHeaders?: boolean } = {}) => {
    const raw = JSON.stringify(body);
    const headers = new Headers(
      opts.stripHeaders ? {} : sign(raw, opts.priv ?? testPriv, opts.timestamp),
    );
    headers.set('Content-Type', 'application/json');
    return new Request('https://feedback.example/discord', { method: 'POST', headers, body: raw });
  };

  // Supabase vars ride along so recordFeedback actually inserts — the point of
  // these tests is the row the arm writes, not the skip when config is absent.
  const discordEnv = (budgetNamespace: unknown = budget().namespace, extra: object = {}) =>
    ({
      ...(envWith(limiter().binding, budgetNamespace) as object),
      SUPABASE_URL: 'https://test.supabase.co',
      SUPABASE_SERVICE_ROLE_KEY: 'test-service-key',
      DISCORD_PUBLIC_KEY: PUB_HEX,
      ...extra,
    }) as never;

  /** Stubs the two outbound calls; records what reached each. */
  function stubFetch(resendStatus = 200) {
    const insert: unknown[] = [];
    const mail: unknown[] = [];
    vi.stubGlobal('fetch', vi.fn(async (url: unknown, init: RequestInit) => {
      const u = String(url);
      if (u.includes('/rest/v1/feedback')) {
        insert.push(JSON.parse(String(init.body)));
        return new Response('', { status: 201 });
      }
      if (u.includes('api.resend.com')) {
        mail.push(JSON.parse(String(init.body)));
        return new Response('{}', { status: resendStatus });
      }
      throw new Error(`unexpected fetch: ${u}`);
    }));
    return { insert, mail };
  }

  const PING = { type: 1 };
  const FEEDBACK_CMD = {
    type: 2, id: '1', token: 't', guild_id: '42', channel_id: '43',
    member: { user: { id: '99', username: 'alice', global_name: 'Alice' } },
    data: {
      name: 'feedback',
      options: [{ name: 'type', value: 'bug' }, { name: 'description', value: 'the thing broke' }],
    },
  };
  const CTX_MENU_CMD = {
    type: 2, id: '2', token: 't', guild_id: '42', channel_id: '43',
    member: { user: { id: '99', username: 'alice', global_name: null } },
    data: {
      name: 'report-to-sidekick',
      target_id: '77',
      resolved: { messages: { '77': { id: '77', content: 'haymaker missing hecatomb' } } },
    },
  };

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('refuses a request signed with the wrong key', async () => {
    const res = await worker.fetch(discordPost(PING, { priv: otherPriv }), discordEnv());
    expect(res.status).toBe(401);
  });

  it('refuses a stale timestamp even when the signature is real', async () => {
    const stale = String(Math.floor(Date.now() / 1000) - 400);
    const res = await worker.fetch(discordPost(PING, { timestamp: stale }), discordEnv());
    expect(res.status).toBe(401);
  });

  it('refuses everything when the public key is unset, signed or not', async () => {
    const env = envWith(limiter().binding) as never;
    const res = await worker.fetch(discordPost(PING), env);
    expect(res.status).toBe(503);
  });

  it('answers the portal ping with PONG and spends nothing', async () => {
    const { insert, mail } = stubFetch();
    const res = await worker.fetch(discordPost(PING), discordEnv());
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ type: 1 });
    expect(insert).toHaveLength(0);
    expect(mail).toHaveLength(0);
  });

  it('records /feedback as a row and a mail, answering ephemerally', async () => {
    const b = budget();
    const { insert, mail } = stubFetch();
    const res = await worker.fetch(discordPost(FEEDBACK_CMD), discordEnv(b.namespace));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body).toMatchObject({ type: 4, data: { flags: 64 } });
    expect(body.data.content).toContain('Reported');
    // The row: the form's columns, the Discord identity in diagnostics, and no
    // account_id — a snowflake is not a UUID.
    expect(insert).toHaveLength(1);
    expect(insert[0]).toMatchObject({
      type: 'bug',
      description: 'the thing broke',
      global_name: 'Alice',
      user_name: 'alice',
      account_id: null,
    });
    expect(insert[0]).toHaveProperty('diagnostics.discord.user_id', '99');
    expect(insert[0]).toHaveProperty('diagnostics.discord.guild_id', '42');
    expect(mail).toHaveLength(1);
    // Charged against the global budget under one fixed key, never a per-IP one.
    expect(b.calls).toEqual(['discord']);
  });

  it('records the context-menu message as an other report', async () => {
    const { insert } = stubFetch();
    const res = await worker.fetch(discordPost(CTX_MENU_CMD), discordEnv());
    expect(res.status).toBe(200);
    expect(insert).toHaveLength(1);
    expect(insert[0]).toMatchObject({
      type: 'other',
      description: 'haymaker missing hecatomb',
      // global_name null falls back to the username.
      global_name: 'alice',
    });
    expect(insert[0]).toHaveProperty('diagnostics.discord.message_id', '77');
  });

  it('answers an incomplete command ephemerally without spending', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { insert, mail } = stubFetch();
    const b = budget();
    const incomplete = {
      ...FEEDBACK_CMD,
      data: { name: 'feedback', options: [{ name: 'type', value: 'bug' }] },
    };
    const res = await worker.fetch(discordPost(incomplete), discordEnv(b.namespace));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body).toMatchObject({ type: 4, data: { flags: 64 } });
    expect(body.data.content).toContain('incomplete');
    expect(insert).toHaveLength(0);
    expect(mail).toHaveLength(0);
    expect(b.calls).toHaveLength(0);
    expect(warn).not.toHaveBeenCalled();
  });

  it('greets an unknown command without spending', async () => {
    const { insert, mail } = stubFetch();
    const unknown = { ...FEEDBACK_CMD, data: { name: 'nonsense', options: [] } };
    const res = await worker.fetch(discordPost(unknown), discordEnv());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body).toMatchObject({ type: 4, data: { flags: 64 } });
    expect(insert).toHaveLength(0);
    expect(mail).toHaveLength(0);
  });

  it('says so when the mail fails, even though the row landed', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    const { insert } = stubFetch(500);
    const res = await worker.fetch(discordPost(FEEDBACK_CMD), discordEnv());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body).toMatchObject({ type: 4, data: { flags: 64 } });
    expect(body.data.content).toContain('Sorry');
    expect(insert).toHaveLength(1);
    expect(err).toHaveBeenCalled();
  });

  // The role gate: Discord-side permissions are the primary enforcement; these
  // grade the Worker's own re-check of member.roles, which must refuse without
  // spending and admit with — and a member object carrying no roles at all
  // cannot pass a configured gate.
  const ROLE = '555';

  it('refuses a caller without the Member role when the gate is set', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { insert, mail } = stubFetch();
    const b = budget();
    const res = await worker.fetch(
      discordPost(FEEDBACK_CMD),
      discordEnv(b.namespace, { DISCORD_MEMBER_ROLE_ID: ROLE }),
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body).toMatchObject({ type: 4, data: { flags: 64 } });
    expect(body.data.content).toContain('Member');
    expect(insert).toHaveLength(0);
    expect(mail).toHaveLength(0);
    expect(b.calls).toHaveLength(0);
    expect(warn).toHaveBeenCalled();
  });

  it('admits a caller carrying the role', async () => {
    const { insert, mail } = stubFetch();
    const cmd = {
      ...FEEDBACK_CMD,
      member: { user: { id: '99', username: 'alice', global_name: 'Alice' }, roles: ['777', ROLE] },
    };
    const res = await worker.fetch(
      discordPost(cmd),
      discordEnv(budget().namespace, { DISCORD_MEMBER_ROLE_ID: ROLE }),
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body.data.content).toContain('Reported');
    expect(insert).toHaveLength(1);
    expect(mail).toHaveLength(1);
  });

  it('admits an administrator without the role, as Discord itself would', async () => {
    const { insert } = stubFetch();
    const cmd = {
      ...FEEDBACK_CMD,
      member: { user: { id: '99', username: 'alice', global_name: 'Alice' }, permissions: '2147483647' },
    };
    const res = await worker.fetch(
      discordPost(cmd),
      discordEnv(budget().namespace, { DISCORD_MEMBER_ROLE_ID: ROLE }),
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body.data.content).toContain('Reported');
    expect(insert).toHaveLength(1);
  });

  it('refuses on a malformed permissions string rather than crashing through', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { insert } = stubFetch();
    const cmd = {
      ...FEEDBACK_CMD,
      member: { user: { id: '99', username: 'alice', global_name: 'Alice' }, permissions: 'not-a-number' },
    };
    const res = await worker.fetch(
      discordPost(cmd),
      discordEnv(budget().namespace, { DISCORD_MEMBER_ROLE_ID: ROLE }),
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { type: number; data: { content: string; flags: number } };
    expect(body.data.content).toContain('Member');
    expect(insert).toHaveLength(0);
  });
});
