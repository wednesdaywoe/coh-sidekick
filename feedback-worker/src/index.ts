/**
 * CoH Planner Feedback Worker
 *
 * Receives feedback form submissions and sends formatted emails via Resend.
 * Deploy: `wrangler deploy`
 * Secrets: `wrangler secret put RESEND_API_KEY` and `wrangler secret put FEEDBACK_EMAIL`,
 * plus `wrangler secret put DESKTOP_CLIENT_TOKEN` for the desktop arm below.
 */

import nacl from 'tweetnacl';
import { capsFrom, type Verdict } from './budget';

// Re-exported because `wrangler.toml` names it as the Durable Object's
// `class_name` and the runtime looks for it on the worker's entrypoint module,
// not on the file that happens to define it.
export { FeedbackBudget } from './budget';

interface Env {
  RESEND_API_KEY: string;
  FEEDBACK_EMAIL: string;
  /**
   * Shared secret the desktop build sends as `X-Sidekick-Desktop`. Unset means the desktop arm
   * is closed and every native submission 403s, which is the behaviour this worker had before
   * the header existed — see `isDesktopClient`.
   */
  DESKTOP_CLIENT_TOKEN?: string;
  /**
   * Cloudflare's simple rate-limit binding, declared in `wrangler.toml` - F12.
   * Optional on the type only so a misconfiguration is a value this code can
   * see; it is refused rather than skipped. See `fetch`.
   */
  FEEDBACK_RATE_LIMIT?: { limit(options: { key: string }): Promise<{ success: boolean }> };
  /**
   * The daily budget - F12. The binding above bounds a burst, approximately;
   * this one is the bound on a day's mail and is exact. Optional on the type
   * for the same reason as the limiter: a binding that did not deploy is a
   * value this code can see and refuse on, rather than a hole it falls through.
   * See `src/budget.ts`.
   */
  FEEDBACK_BUDGET?: DurableObjectNamespace;
  /**
   * The two caps, from `[vars]` in `wrangler.toml` - F12. Read HERE, per
   * request, rather than inside the Durable Object: a running object keeps the
   * env it was constructed with, so a cap read in there answers with whatever
   * was deployed when it last woke up. Measured, not assumed - see
   * `FeedbackBudget`.
   */
  FEEDBACK_DAILY_BUDGET?: string;
  FEEDBACK_DAILY_PER_IP?: string;
  /**
   * Account ids whose feedback is dropped, comma or space separated. A secret
   * rather than a var so the list stays out of the public repo. Unset blocks no one.
   */
  BLOCKED_USER_IDS?: string;
  /**
   * The `feedback` table's home and its service_role key. The insert is best
   * effort: when either is absent the table write is skipped and the email path
   * — the original — is unaffected. See `recordFeedback`.
   */
  SUPABASE_URL?: string;
  SUPABASE_SERVICE_ROLE_KEY?: string;
  /**
   * The Discord application's public key, which verifies the Ed25119 signature
   * every interaction carries. Unset closes the /discord arm rather than
   * admitting every caller, like the desktop token above.
   */
  DISCORD_PUBLIC_KEY?: string;
  /**
   * The role whose holders may report (owner's decision, 2026-12-12). Discord's
   * per-command permissions hide the commands from everyone else and never send
   * their interactions; this re-checks the interaction's member roles (admins
   * pass, as they do in Discord itself), so a slipped permission edit cannot
   * open the queue. A role id is public, so it rides in [vars]; unset means no
   * Worker-side check — the Discord-side permissions are the primary gate
   * either way.
   */
  DISCORD_MEMBER_ROLE_ID?: string;
}

interface BuildContext {
  archetype: string;
  level: number;
  primary: string;
  secondary: string;
  pools: string[];
  epicPool: string | null;
  powerCount: number;
  slotCount: number;
}

interface DiagnosticsSnapshot {
  app?: { version?: string; buildTime?: string };
  env?: {
    userAgent?: string;
    viewport?: { width?: number; height?: number };
    datasetId?: string;
    url?: string;
  };
  ui?: Record<string, unknown>;
  /**
   * What the Discord arm attaches: who said it and where. Snowflakes are not
   * account UUIDs, so they never ride in `account_id` — they live here and in
   * global_name/user_name.
   */
  discord?: {
    user_id?: string;
    username?: string;
    global_name?: string;
    guild_id?: string;
    channel_id?: string;
    message_id?: string;
  };
}

interface FeedbackPayload {
  type: 'bug' | 'suggestion' | 'other';
  description: string;
  globalName?: string;
  /** Supabase account UUID, auto-attached when the submitter is logged in */
  userId?: string;
  /** Display name of the signed-in account (Discord name / email) */
  userName?: string;
  buildContext?: BuildContext;
  buildSnapshot?: string;
  diagnostics?: DiagnosticsSnapshot;
  userAgent: string;
  timestamp: string;
}

const ALLOWED_ORIGINS = [
  'https://coh-sidekick.com',
  // The 1.0 rebuild's web build, served beside the beta while it is tested
  // (coh-sidekick-rebuild's wrangler.toml). Same inbox, same form contract.
  'https://next.coh-sidekick.com',
  'https://wednesdaywoe.github.io',
  'http://localhost:3000',
];

/**
 * Is this `Origin` one of ours - F12.
 *
 * Exact match, and the exactness is the fix. This was `ALLOWED_ORIGINS.some(o
 * => origin.startsWith(o))`, and an `Origin` header is a scheme, host and port
 * with no path, so a prefix match is a suffix wildcard on the host:
 * `https://coh-sidekick.com.evil.test` passed, and `getCorsHeaders` then
 * echoed it back as `Access-Control-Allow-Origin`. That is the one thing this
 * list exists to stop - a page the attacker controls, posting from a real
 * browser - so the list was defeated in exactly its own subject.
 *
 * This is browser hygiene and not authentication; nothing stops a native
 * client sending any `Origin` it likes. The bound on that is the rate limit,
 * and the shared secret on the desktop arm.
 */
export function isOriginAllowed(origin: string | null): boolean {
  return origin !== null && ALLOWED_ORIGINS.includes(origin);
}

/**
 * The most a submission may weigh - F12. `request.json()` on an unbounded body
 * is an allocation the sender chooses, and `buildSnapshot` rides out again as
 * a base64 attachment, so an accepted body is spent twice.
 */
export const MAX_BODY_BYTES = 1024 * 1024;

/** The header the desktop build carries in place of an `Origin` the browser would have set. */
const DESKTOP_CLIENT_HEADER = 'X-Sidekick-Desktop';

/**
 * Is this the desktop build?
 *
 * The origin allow-list above is browser hygiene: it stops another site's page posting here with
 * a user's cookies attached. It was never a defence against a native client, which sets whatever
 * headers it likes — and native `reqwest` sets no `Origin` at all, so the desktop app 403'd on
 * every submission from the day it shipped (F35). This is the door for it.
 *
 * It is a shared secret rather than a marker header because a marker anyone can read in a public
 * repository admits anyone, and this worker spends Resend mail on what it admits. A token baked
 * into a shipped binary is not a real secret either — it raises the cost from reading a source
 * file to unpacking a bundle, and no further. What bounds the damage is that the token is
 * rotatable here without shipping a new build to anyone but the RC group.
 *
 * Fails closed: an unconfigured `DESKTOP_CLIENT_TOKEN` refuses every native submission rather
 * than admitting all of them.
 */
function isDesktopClient(request: Request, env: Env): boolean {
  const expected = env.DESKTOP_CLIENT_TOKEN;
  if (!expected) return false;
  const presented = request.headers.get(DESKTOP_CLIENT_HEADER);
  if (!presented) return false;
  return timingSafeEqual(presented, expected);
}

/** Compare without leaking the matching prefix through timing. */
function timingSafeEqual(a: string, b: string): boolean {
  const encoder = new TextEncoder();
  const left = encoder.encode(a);
  const right = encoder.encode(b);
  if (left.length !== right.length) return false;
  let diff = 0;
  for (let i = 0; i < left.length; i += 1) diff |= left[i] ^ right[i];
  return diff === 0;
}

/**
 * Is this report from a blocked account. The id is the client's own claim, so
 * this stops a signed-in sender and nobody who signs out or forges it.
 */
export function isBlockedUser(userId: unknown, env: Env): boolean {
  if (typeof userId !== 'string' || !env.BLOCKED_USER_IDS) return false;
  const blocked = env.BLOCKED_USER_IDS.toLowerCase().split(/[\s,]+/).filter(Boolean);
  return blocked.includes(userId.trim().toLowerCase());
}

function getCorsHeaders(origin: string | null): Record<string, string> {
  const allowed = isOriginAllowed(origin);
  return {
    'Access-Control-Allow-Origin': allowed ? origin! : ALLOWED_ORIGINS[0],
    'Access-Control-Allow-Methods': 'POST, OPTIONS',
    'Access-Control-Allow-Headers': 'Content-Type',
  };
}

/**
 * F12/R78. Takes `unknown`, not `string`, and that is the fix rather than a
 * convenience. Nothing validates the payload at runtime — it is `JSON.parse`
 * cast to an interface — so a field TypeScript calls a `number` is whatever the
 * sender put there. Typed as `string` this function was simply not called on
 * the three numeric build-context fields, and `ctx.level` went into the email
 * raw; typed as `unknown` there is no field it cannot be called on, so the
 * table below cannot grow a hole by gaining a row. It also stops throwing:
 * `str.replace` on a `null` the sender chose would have taken the whole
 * request out with it.
 */
function escapeHtml(value: unknown): string {
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function fmtVal(v: unknown): string {
  if (v === null || v === undefined) return '<em style="color:#64748b">—</em>';
  if (typeof v === 'boolean') return v
    ? '<span style="color:#34d399">on</span>'
    : '<span style="color:#94a3b8">off</span>';
  if (typeof v === 'number' || typeof v === 'string') return escapeHtml(String(v));
  if (Array.isArray(v)) {
    return v.length === 0
      ? '<em style="color:#64748b">(empty)</em>'
      : escapeHtml(v.map(String).join(', '));
  }
  // object — show keys with truthy values, or full JSON if small
  const json = JSON.stringify(v);
  if (json.length <= 80) return `<code style="color:#e2e8f0">${escapeHtml(json)}</code>`;
  return `<code style="color:#e2e8f0">${escapeHtml(json.slice(0, 80))}…</code>`;
}

function diagnosticsRow(label: string, value: unknown): string {
  return `<tr>
    <td style="color:#64748b; padding:3px 8px; font-size:12px;">${escapeHtml(label)}</td>
    <td style="color:#e2e8f0; padding:3px 8px; font-size:12px;">${fmtVal(value)}</td>
  </tr>`;
}

function buildDiagnosticsHtml(d: { app?: any; env?: any; ui?: any }): string {
  const app = d.app ?? {};
  const env = d.env ?? {};
  const ui = d.ui ?? {};
  const viewport = env.viewport ? `${env.viewport.width}×${env.viewport.height}` : null;

  const rows = [
    diagnosticsRow('App version', app.version),
    diagnosticsRow('Build time', app.buildTime),
    diagnosticsRow('Dataset', env.datasetId),
    diagnosticsRow('Viewport', viewport),
    diagnosticsRow('URL', env.url),
    diagnosticsRow('Level Up Mode', ui.levelUpMode),
    diagnosticsRow('Combat Mode', ui.combatMode),
    diagnosticsRow('Exemplar Mode', ui.exemplarMode === true ? `on (lvl ${ui.exemplarLevel})` : false),
    diagnosticsRow('Attunement', ui.attunementEnabled),
    diagnosticsRow('Global IO Level', ui.globalIOLevel),
    diagnosticsRow('Global Boost', ui.globalBoostLevel),
    diagnosticsRow('Target Level Offset', ui.targetLevelOffset),
    diagnosticsRow('ArcanaTime', ui.useArcanaTime),
    diagnosticsRow('Procs in DPS', ui.includeProcDamageInDPS),
    diagnosticsRow('Proc Settings', ui.procSettings),
    diagnosticsRow('Damage Display', ui.damageDisplayMode),
    diagnosticsRow('Power View', ui.powerViewMode),
    diagnosticsRow('Selected Branch', ui.selectedBranch),
    diagnosticsRow('Incarnate Level Shift', ui.incarnateLevelShiftActive),
    diagnosticsRow('Incarnate Active', ui.incarnateActive),
    diagnosticsRow('Mechanic Adjusters (on)', ui.mechanicAdjusters),
    diagnosticsRow('Global Adjusters (on)', ui.globalAdjusters),
    diagnosticsRow('Targets Hit (non-zero)', ui.targetsHitValues),
    diagnosticsRow('Tracked Stats', ui.trackedStats),
    diagnosticsRow('Perma Tracked', ui.permaTrackedPowers),
  ];

  // AT-conditional keys — render any UI key not already shown above
  const renderedKeys = new Set([
    'levelUpMode', 'combatMode', 'exemplarMode', 'exemplarLevel',
    'attunementEnabled', 'globalIOLevel', 'globalBoostLevel',
    'targetLevelOffset', 'procSettings', 'includeProcDamageInDPS',
    'useArcanaTime', 'damageDisplayMode', 'incarnateActive',
    'incarnateLevelShiftActive', 'selectedBranch', 'powerViewMode',
    'targetsHitValues', 'mechanicAdjusters', 'globalAdjusters',
    'trackedStats', 'permaTrackedPowers',
  ]);
  for (const [key, value] of Object.entries(ui)) {
    if (renderedKeys.has(key)) continue;
    rows.push(diagnosticsRow(key, value));
  }

  return `
    <h3 style="color: #94a3b8; margin-top: 16px;">Diagnostics</h3>
    <table style="width: 100%; border-collapse: collapse;">
      ${rows.join('')}
    </table>`;
}

function buildEmailHtml(payload: FeedbackPayload): string {
  const typeLabel: Record<string, string> = {
    bug: 'Bug Report',
    suggestion: 'Feature Suggestion',
    other: 'General Feedback',
  };

  const typeColor: Record<string, string> = {
    bug: '#ef4444',
    suggestion: '#3b82f6',
    other: '#8b5cf6',
  };

  const label = typeLabel[payload.type] || 'Feedback';
  const color = typeColor[payload.type] || '#8b5cf6';

  let contextHtml = '';
  if (payload.buildContext) {
    const ctx = payload.buildContext;
    contextHtml = `
      <h3 style="color: #94a3b8; margin-top: 16px;">Build Context</h3>
      <table style="width: 100%; border-collapse: collapse;">
        <tr><td style="color: #64748b; padding: 4px 8px;">Archetype</td><td style="color: #e2e8f0; padding: 4px 8px;">${escapeHtml(ctx.archetype)}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Level</td><td style="color: #e2e8f0; padding: 4px 8px;">${escapeHtml(ctx.level)}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Primary</td><td style="color: #e2e8f0; padding: 4px 8px;">${escapeHtml(ctx.primary)}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Secondary</td><td style="color: #e2e8f0; padding: 4px 8px;">${escapeHtml(ctx.secondary)}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Pools</td><td style="color: #e2e8f0; padding: 4px 8px;">${Array.isArray(ctx.pools) && ctx.pools.length > 0 ? ctx.pools.map(escapeHtml).join(', ') : 'None'}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Epic Pool</td><td style="color: #e2e8f0; padding: 4px 8px;">${ctx.epicPool ? escapeHtml(ctx.epicPool) : 'None'}</td></tr>
        <tr><td style="color: #64748b; padding: 4px 8px;">Powers / Slots</td><td style="color: #e2e8f0; padding: 4px 8px;">${escapeHtml(ctx.powerCount)} / ${escapeHtml(ctx.slotCount)}</td></tr>
      </table>`;
  }

  let accountHtml = '';
  if (payload.userId || payload.userName) {
    accountHtml = `
      <h3 style="color: #94a3b8; margin-top: 16px;">Account</h3>
      <table style="width: 100%; border-collapse: collapse;">
        ${payload.userName ? `<tr><td style="color: #64748b; padding: 4px 8px;">Name</td><td style="color: #60a5fa; padding: 4px 8px;">${escapeHtml(payload.userName)}</td></tr>` : ''}
        ${payload.userId ? `<tr><td style="color: #64748b; padding: 4px 8px;">User ID</td><td style="color: #e2e8f0; padding: 4px 8px;"><code>${escapeHtml(payload.userId)}</code></td></tr>` : ''}
      </table>`;
  }

  let contactHtml = '';
  if (payload.globalName) {
    contactHtml = `
      <h3 style="color: #94a3b8; margin-top: 16px;">Global Name</h3>
      <p style="color: #60a5fa;">${escapeHtml(payload.globalName)}</p>`;
  }

  let snapshotHtml = '';
  if (payload.buildSnapshot) {
    snapshotHtml = `
      <h3 style="color: #94a3b8; margin-top: 16px;">Build Snapshot</h3>
      <p style="color: #60a5fa; font-size: 13px;">Attached as .json file (build + diagnostics)</p>`;
  }

  let diagnosticsHtml = '';
  if (payload.diagnostics) {
    diagnosticsHtml = buildDiagnosticsHtml(payload.diagnostics);
  }

  return `
    <div style="font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; max-width: 600px; margin: 0 auto;">
      <div style="background: ${color}; color: white; padding: 12px 20px; border-radius: 8px 8px 0 0;">
        <h2 style="margin: 0; font-size: 18px;">${label}</h2>
      </div>
      <div style="background: #1e293b; color: #e2e8f0; padding: 20px; border-radius: 0 0 8px 8px;">
        <h3 style="color: #94a3b8; margin-top: 0;">Description</h3>
        <p style="white-space: pre-wrap; line-height: 1.5;">${escapeHtml(payload.description)}</p>
        ${accountHtml}
        ${contactHtml}
        ${contextHtml}
        ${diagnosticsHtml}
        ${snapshotHtml}
        <hr style="border: none; border-top: 1px solid #334155; margin: 16px 0;" />
        <p style="color: #64748b; font-size: 12px; margin-bottom: 0;">
          Sent: ${escapeHtml(payload.timestamp)}<br/>
          UA: ${escapeHtml(payload.userAgent)}
        </p>
      </div>
    </div>`;
}

/**
 * Charge one submission against the daily budget - F12.
 *
 * `idFromName('budget')` is a constant, so there is exactly one instance and
 * the global counter is a real total rather than a per-location estimate. That
 * single instance is the whole point and also the whole cost: every admitted
 * submission serialises through it. At a feedback form's volume that is a
 * round trip; at a hot path it would be a bottleneck, and this is not one.
 *
 * Not wrapped in a try/catch. An object that cannot be reached is not a
 * submission that should be relayed, and the handler's outer catch already
 * answers 500 — which is the failing-closed direction.
 */
async function spend(env: Env, ip: string, perIpCap?: number): Promise<Verdict> {
  const namespace = env.FEEDBACK_BUDGET!;
  const stub = namespace.get(namespace.idFromName('budget'));
  // The caps ride along with the request. See `FeedbackBudget`'s comment: a
  // running Durable Object keeps the env it was constructed with, so a cap
  // read inside the object answers with whatever was deployed when it woke up.
  const caps = capsFrom(env);
  // `perIpCap` overrides the per-address cap. The Discord arm passes one that
  // never binds: Discord's egress addresses are shared infrastructure, so a
  // real per-IP bucket there is meaningless — the fixed 'discord' ledger key
  // plus the global budget are the bound. See `handleDiscord`.
  const perIp = perIpCap ?? caps.perIp;
  const response = await stub.fetch(
    `https://budget/spend?ip=${encodeURIComponent(ip)}&global=${caps.global}&perIp=${perIp}`,
  );
  return response.json();
}

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
// The feedback table's CHECK on build_snapshot, in bytes of UTF-8.
const MAX_SNAPSHOT_BYTES = 1048576;

/**
 * Maps one admitted submission onto the `feedback` table's columns. `account_id`
 * is set only for a real UUID (the column is typed uuid; a sender-chosen string
 * would fail the insert and lose the row), and a snapshot over the column's byte
 * cap is dropped so it costs the snapshot and not the whole report.
 */
export function feedbackRow(payload: FeedbackPayload): Record<string, unknown> {
  const row: Record<string, unknown> = {
    type: payload.type,
    description: payload.description,
    global_name: payload.globalName ?? null,
    account_id: UUID_RE.test(payload.userId ?? '') ? payload.userId : null,
    user_name: payload.userName ?? null,
    build_context: payload.buildContext ?? null,
    diagnostics: payload.diagnostics ?? null,
  };
  if (payload.buildSnapshot && new TextEncoder().encode(payload.buildSnapshot).length <= MAX_SNAPSHOT_BYTES) {
    row.build_snapshot = payload.buildSnapshot;
  }
  return row;
}

/**
 * Records one admitted submission in the `feedback` table so a session can pull
 * the unworked reports. Best effort: the email is the channel that has always
 * existed, so a failure — or a hang, cut off at 5s — is logged and the mail goes
 * out regardless. Skipped when the Supabase config is absent.
 */
async function recordFeedback(payload: FeedbackPayload, env: Env): Promise<void> {
  if (!env.SUPABASE_URL || !env.SUPABASE_SERVICE_ROLE_KEY) return;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 5000);
  try {
    const res = await fetch(`${env.SUPABASE_URL}/rest/v1/feedback`, {
      method: 'POST',
      headers: {
        apikey: env.SUPABASE_SERVICE_ROLE_KEY,
        Authorization: `Bearer ${env.SUPABASE_SERVICE_ROLE_KEY}`,
        'Content-Type': 'application/json',
        Prefer: 'return=minimal',
      },
      body: JSON.stringify(feedbackRow(payload)),
      signal: controller.signal,
    });
    if (!res.ok) {
      console.error('feedback insert failed:', res.status, await res.text());
    }
  } catch (err) {
    console.error('feedback insert failed:', err);
  } finally {
    clearTimeout(timer);
  }
}

/**
 * The admission path both arms share: the row first, then the mail, so a
 * Discord report records and emails through the same code as a form one.
 * Returns whether Resend accepted the mail — `false` means the report exists
 * only in the table, and each caller decides how to say that. A network
 * failure throws; the callers answer with their own error shapes for it.
 */
async function deliver(payload: FeedbackPayload, env: Env): Promise<boolean> {
  // The row, so a session can pull it. Best effort: recordFeedback logs a
  // failure and returns, so the email goes out regardless.
  await recordFeedback(payload, env);

  // Truncate description to prevent abuse
  const description = payload.description.substring(0, 5000);
  // Remove newlines from subject (email subjects must be single-line)
  const subjectPreview = description.substring(0, 60).replace(/[\r\n]+/g, ' ').trim();
  const subject = `[CoH Planner] ${payload.type}: ${subjectPreview}${description.length > 60 ? '...' : ''}`;

  // Build the email payload
  const emailPayload: Record<string, unknown> = {
    from: 'CoH Planner <onboarding@resend.dev>',
    to: env.FEEDBACK_EMAIL,
    subject,
    html: buildEmailHtml({ ...payload, description }),
  };

  // Attach build snapshot as a .json file if included
  if (payload.buildSnapshot) {
    // Generate a filename from the build name or timestamp
    let buildName = 'build';
    let parsedSnapshot: Record<string, unknown> | null = null;
    try {
      parsedSnapshot = JSON.parse(payload.buildSnapshot);
      const buildObj = parsedSnapshot && (parsedSnapshot.build as { name?: string } | undefined);
      if (buildObj?.name) {
        buildName = buildObj.name.replace(/[^a-zA-Z0-9_-]/g, '_').substring(0, 40);
      }
    } catch { /* use default */ }

    const timestamp = new Date().toISOString().slice(0, 10);
    const filename = `${buildName}_${timestamp}.json`;

    // Splice diagnostics into the attached JSON so triage has everything
    // in one file. The build importer ignores unknown top-level keys, so
    // re-importing the file still works.
    let prettyJson: string;
    if (parsedSnapshot) {
      if (payload.diagnostics) {
        parsedSnapshot.diagnostics = payload.diagnostics;
      }
      prettyJson = JSON.stringify(parsedSnapshot, null, 2);
    } else {
      prettyJson = payload.buildSnapshot;
    }

    // Resend accepts base64-encoded attachments
    const base64Content = btoa(unescape(encodeURIComponent(prettyJson)));
    emailPayload.attachments = [{
      filename,
      content: base64Content,
      type: 'application/json',
    }];
  }

  const resendResponse = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: {
      'Authorization': `Bearer ${env.RESEND_API_KEY}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(emailPayload),
  });

  if (!resendResponse.ok) {
    const error = await resendResponse.text();
    console.error('Resend error:', error);
    return false;
  }
  return true;
}

// ---- The Discord arm -------------------------------------------------------
//
// Interactions arrive as signed HTTP POSTs at /discord and are answered with
// interaction responses — no browser origin, no CORS, no gateway, no bot
// token: responding is the interaction's own token, inline. What a user sees
// is an ephemeral confirmation; what the owner gets is the same row and the
// same email as an in-app report.

/** The slice of the interaction object this arm reads. */
interface DiscordInteraction {
  type: number;
  id?: string;
  guild_id?: string;
  channel_id?: string;
  member?: { user?: { id?: string; username?: string; global_name?: string | null }; roles?: string[]; permissions?: string };
  user?: { id?: string; username?: string; global_name?: string | null };
  data?: {
    name?: string;
    target_id?: string;
    options?: { name?: string; value?: unknown }[];
    resolved?: { messages?: Record<string, { id?: string; content?: string }> };
  };
}

const DISCORD_INTERACTION_PING = 1;
const DISCORD_INTERACTION_COMMAND = 2;
const DISCORD_RESPONSE_PONG = 1;
const DISCORD_RESPONSE_CHANNEL_MESSAGE = 4;
const DISCORD_FLAG_EPHEMERAL = 64; // 1 << 6
// Discord interactions are small; this only stops an unbounded read before
// the signature check, the same shape as the form arm's body cap.
const DISCORD_MAX_BODY_BYTES = 262144;
// A captured request is signed, so the window is what bounds replay.
const DISCORD_FRESHNESS_SECONDS = 300;

function discordJson(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

/** The confirmation the invoker alone sees; the channel stays clean. */
function ephemeral(content: string): Response {
  return discordJson({
    type: DISCORD_RESPONSE_CHANNEL_MESSAGE,
    data: { content, flags: DISCORD_FLAG_EPHEMERAL },
  });
}

function hexToBytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}

/**
 * Verifies one interaction the way Discord signs them: Ed25119 over
 * `timestamp + raw body`, plus a freshness window so a captured request
 * cannot be replayed. tweetnacl is the same primitive discord-interactions'
 * verifyKey uses on Workers; native WebCrypto Ed25119 is unconfirmed there,
 * so nothing here depends on it.
 */
function verifyDiscord(request: Request, raw: string, publicKey: string): boolean {
  const signature = request.headers.get('x-signature-ed25519');
  const timestamp = request.headers.get('x-signature-timestamp');
  if (!signature || !timestamp) return false;
  const seconds = Number(timestamp);
  if (!Number.isFinite(seconds)) return false;
  if (Math.abs(Date.now() / 1000 - seconds) > DISCORD_FRESHNESS_SECONDS) return false;
  try {
    const message = new TextEncoder().encode(timestamp + raw);
    return nacl.sign.detached.verify(message, hexToBytes(signature), hexToBytes(publicKey));
  } catch {
    return false;
  }
}

function asFeedbackType(value: unknown): 'bug' | 'suggestion' | 'other' | null {
  return value === 'bug' || value === 'suggestion' || value === 'other' ? value : null;
}

interface MappedCommand {
  ok: boolean;
  error?: string;
  payload?: FeedbackPayload;
}

/**
 * Maps one application command onto the same FeedbackPayload the form sends.
 * /feedback carries the type and description; the context menu takes the
 * message it was invoked on as the description, typed 'other' — classification
 * is the owner's in the queue, not a guess from the message. Snowflake ids
 * ride in diagnostics.discord; `userId` stays unset, so `account_id` is null.
 */
function mapDiscordCommand(interaction: DiscordInteraction): MappedCommand | null {
  const data = interaction.data;
  if (!data?.name) return null;
  const who = interaction.member?.user ?? interaction.user;
  const base = {
    globalName: who?.global_name || who?.username || undefined,
    userName: who?.username,
    userAgent: 'discord-interaction',
    timestamp: new Date().toISOString(),
    diagnostics: {
      discord: {
        user_id: who?.id,
        username: who?.username,
        global_name: who?.global_name ?? undefined,
        guild_id: interaction.guild_id,
        channel_id: interaction.channel_id,
      },
    },
  };

  if (data.name === 'feedback') {
    const options = data.options ?? [];
    const type = asFeedbackType(options.find((o) => o.name === 'type')?.value);
    const description = options.find((o) => o.name === 'description')?.value;
    if (!type) {
      return { ok: false, error: 'That report looks incomplete — /feedback needs a type.' };
    }
    if (typeof description !== 'string' || !description.trim()) {
      return { ok: false, error: 'That report looks incomplete — /feedback needs a description.' };
    }
    return { ok: true, payload: { ...base, type, description } };
  }

  if (data.name === 'report-to-sidekick') {
    const message = data.target_id ? data.resolved?.messages?.[data.target_id] : undefined;
    const description = message?.content;
    if (typeof description !== 'string' || !description.trim()) {
      return { ok: false, error: 'I could not read that message — try /feedback instead.' };
    }
    return {
      ok: true,
      payload: {
        ...base,
        type: 'other',
        description,
        diagnostics: {
          discord: { ...base.diagnostics.discord, message_id: message?.id ?? data.target_id },
        },
      },
    };
  }

  return null;
}

async function handleDiscord(request: Request, env: Env): Promise<Response> {
  if (request.method !== 'POST') return discordJson({ error: 'Method not allowed' }, 405);

  // Fails closed, like the desktop arm and the bindings below: an
  // unconfigured key must not read as "no verification needed".
  if (!env.DISCORD_PUBLIC_KEY) {
    console.error('DISCORD_PUBLIC_KEY is missing; refusing interactions rather than trusting them');
    return discordJson({ error: 'Feedback is temporarily unavailable' }, 503);
  }

  const declaredLength = Number(request.headers.get('Content-Length') ?? '0');
  if (declaredLength > DISCORD_MAX_BODY_BYTES) {
    return discordJson({ error: 'Interaction too large' }, 413);
  }
  const raw = await request.text();
  if (raw.length > DISCORD_MAX_BODY_BYTES) {
    return discordJson({ error: 'Interaction too large' }, 413);
  }

  if (!verifyDiscord(request, raw, env.DISCORD_PUBLIC_KEY)) {
    console.warn('discord interaction refused: bad signature or stale timestamp');
    return discordJson({ error: 'Bad request signature.' }, 401);
  }

  let interaction: DiscordInteraction;
  try {
    interaction = JSON.parse(raw);
  } catch {
    return discordJson({ error: 'Invalid JSON' }, 400);
  }

  if (interaction.type === DISCORD_INTERACTION_PING) {
    // The portal's handshake when the Interactions Endpoint URL is saved.
    return discordJson({ type: DISCORD_RESPONSE_PONG });
  }
  if (interaction.type !== DISCORD_INTERACTION_COMMAND) {
    return discordJson({ error: 'Unknown interaction type' }, 400);
  }

  // The role gate: reports are for Member-role holders. Discord's own command
  // permissions are the primary enforcement — non-holders are never offered the
  // command — and this re-checks the interaction's member.roles so a slipped
  // permission edit cannot open the queue. A member object without roles cannot
  // carry the gate, so it refuses too; the var unset means no Worker-side check.
  // Administrators pass, mirroring Discord's own rule that they can use all
  // commands, so the two enforcement layers never disagree about who is in.
  if (env.DISCORD_MEMBER_ROLE_ID) {
    const roles = interaction.member?.roles ?? [];
    let admin = false;
    try {
      admin = (BigInt(interaction.member?.permissions ?? '0') & 8n) === 8n;
    } catch { /* a malformed permissions string is no admin */ }
    if (!roles.includes(env.DISCORD_MEMBER_ROLE_ID) && !admin) {
      console.warn('discord interaction refused: caller lacks the Member role');
      return ephemeral('Sidekick feedback is open to Members — the Member role unlocks these commands.');
    }
  }

  const mapped = mapDiscordCommand(interaction);
  if (mapped === null) {
    console.warn('discord interaction for an unknown command:', interaction.data?.name);
    return ephemeral('I could not read that as a report — use /feedback, or a message\'s "Report to Sidekick".');
  }
  if (!mapped.ok) return ephemeral(mapped.error!);

  if (!env.FEEDBACK_BUDGET) {
    console.error('FEEDBACK_BUDGET binding is missing; refusing rather than relaying');
    return discordJson({ error: 'Feedback is temporarily unavailable' }, 503);
  }
  // The global budget is the bound on Resend spend, and it is charged here.
  // The per-address cap is overridden to a number that never binds: Discord's
  // egress addresses are shared infrastructure, so a per-IP bucket there
  // would punish everyone for one busy channel. The fixed 'discord' key keeps
  // the ledger readable.
  const verdict = await spend(env, 'discord', Number.MAX_SAFE_INTEGER);
  if (!verdict.ok) {
    const error = verdict.refused === 'per-ip'
      ? 'Sidekick is getting a lot of reports today. Please try again tomorrow.'
      : 'Feedback has hit its daily limit. Please try again tomorrow.';
    console.warn(`discord feedback refused by the ${verdict.refused} daily cap`);
    return ephemeral(error);
  }

  const failed = ephemeral('Sorry — your report could not be recorded. Please try again, or use the in-app feedback form.');
  let sent: boolean;
  try {
    sent = await deliver(mapped.payload!, env);
  } catch (err) {
    console.error('discord feedback delivery error:', err);
    return failed;
  }
  return sent ? ephemeral('Reported — thank you.') : failed;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    // The Discord arm first: interactions arrive signed, not from a browser
    // origin, and answer with interaction responses rather than CORS JSON.
    if (new URL(request.url).pathname === '/discord') {
      return handleDiscord(request, env);
    }

    const origin = request.headers.get('Origin');
    const corsHeaders = getCorsHeaders(origin);

    // CORS preflight
    if (request.method === 'OPTIONS') {
      return new Response(null, { status: 204, headers: corsHeaders });
    }

    if (request.method !== 'POST') {
      return new Response(JSON.stringify({ error: 'Method not allowed' }), {
        status: 405,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    // Validate origin in production — or accept the desktop build, which has no origin to send
    const isAllowed = isOriginAllowed(origin) || isDesktopClient(request, env);
    if (!isAllowed) {
      return new Response(JSON.stringify({ error: 'Forbidden' }), {
        status: 403,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    // ---- What it costs to be admitted (F12) ----
    // The allow-list above is a check on who is asking, not on how often, and
    // this worker spends Resend mail on everything it admits. Keyed on
    // `cf-connecting-ip`: the account id on the payload is the client's own
    // claim, unverified, so keying on it would let the sender pick their
    // bucket - the defect F10 was filed for and did not have.
    if (!env.FEEDBACK_RATE_LIMIT) {
      // Fails closed, like the desktop arm above and for the same reason: a
      // binding that did not deploy must not read as "no limit configured".
      console.error('FEEDBACK_RATE_LIMIT binding is missing; refusing rather than relaying');
      return new Response(JSON.stringify({ error: 'Feedback is temporarily unavailable' }), {
        status: 503,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }
    const { success } = await env.FEEDBACK_RATE_LIMIT.limit({
      key: request.headers.get('CF-Connecting-IP') ?? 'unknown',
    });
    if (!success) {
      return new Response(
        JSON.stringify({ error: 'Too many submissions. Please try again in a minute.' }),
        {
          status: 429,
          headers: { ...corsHeaders, 'Content-Type': 'application/json', 'Retry-After': '60' },
        },
      );
    }

    // Declared length first, so an oversized body is refused before it is
    // read. A sender who omits `Content-Length` is caught by the second check
    // below, which measures what actually arrived.
    const declaredLength = Number(request.headers.get('Content-Length') ?? '0');
    if (declaredLength > MAX_BODY_BYTES) {
      return new Response(JSON.stringify({ error: 'Feedback is too large' }), {
        status: 413,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    let payload: FeedbackPayload;
    try {
      const raw = await request.text();
      if (raw.length > MAX_BODY_BYTES) {
        return new Response(JSON.stringify({ error: 'Feedback is too large' }), {
          status: 413,
          headers: { ...corsHeaders, 'Content-Type': 'application/json' },
        });
      }
      payload = JSON.parse(raw);
    } catch {
      return new Response(JSON.stringify({ error: 'Invalid JSON' }), {
        status: 400,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    // Validate required fields
    if (!payload.description?.trim() || !payload.type) {
      return new Response(JSON.stringify({ error: 'Missing required fields' }), {
        status: 400,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    if (!['bug', 'suggestion', 'other'].includes(payload.type)) {
      return new Response(JSON.stringify({ error: 'Invalid feedback type' }), {
        status: 400,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }

    // A blocked account is told so. `blocked` lets the app show `error` alone,
    // without the status code. Before the budget, so it costs nothing.
    if (isBlockedUser(payload.userId, env)) {
      console.warn('feedback refused: blocked account');
      return new Response(
        JSON.stringify({ error: 'Feedback from this account has been turned off.', blocked: true }),
        { status: 403, headers: { ...corsHeaders, 'Content-Type': 'application/json' } },
      );
    }

    // ---- What a day of being admitted costs (F12) ----
    // The limiter above bounds a burst and is approximate while doing it; this
    // is the bound on the day's mail, and it is exact because every admitted
    // submission serialises through one Durable Object. It is charged HERE
    // rather than beside the limiter on purpose: everything above this line
    // can be refused for free, and a budget charged before validation is
    // drainable with bodies that 400 — which would convert a bound on spend
    // into an outage for everybody else. Below this line the submission is
    // valid and is going to become mail.
    if (!env.FEEDBACK_BUDGET) {
      // Fails closed, like the limiter and the desktop arm. Same reasoning:
      // a binding that did not deploy must not read as "no budget configured".
      console.error('FEEDBACK_BUDGET binding is missing; refusing rather than relaying');
      return new Response(JSON.stringify({ error: 'Feedback is temporarily unavailable' }), {
        status: 503,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }
    const verdict = await spend(env, request.headers.get('CF-Connecting-IP') ?? 'unknown');
    if (!verdict.ok) {
      // Both refusals are 429 rather than one of them being a 503: this is
      // rate limiting in both cases, and 503 already means "the binding is
      // missing", which is a different thing a log should be able to tell
      // apart. The two messages differ because the remedies do — one is the
      // caller's own doing and the other is not.
      const error = verdict.refused === 'per-ip'
        ? 'You have sent a lot of feedback today. Please try again tomorrow.'
        : 'Feedback has hit its daily limit. Please try again tomorrow.';
      console.warn(`feedback refused by the ${verdict.refused} daily cap`);
      return new Response(JSON.stringify({ error }), {
        status: 429,
        headers: {
          ...corsHeaders,
          'Content-Type': 'application/json',
          'Retry-After': String(verdict.resetIn),
        },
      });
    }

    // The row and the mail: deliver() is the path both arms share, so the
    // Discord arm records and emails through the same code as this one.
    let sent: boolean;
    try {
      sent = await deliver(payload, env);
    } catch (err) {
      console.error('Worker error:', err);
      return new Response(JSON.stringify({ error: 'Internal error' }), {
        status: 500,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }
    if (!sent) {
      return new Response(JSON.stringify({ error: 'Failed to send feedback' }), {
        status: 502,
        headers: { ...corsHeaders, 'Content-Type': 'application/json' },
      });
    }
    return new Response(JSON.stringify({ success: true }), {
      status: 200,
      headers: { ...corsHeaders, 'Content-Type': 'application/json' },
    });
  },
};