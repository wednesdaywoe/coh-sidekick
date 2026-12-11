#!/usr/bin/env node
/**
 * fetch-feedback.cjs — the read side of the feedback table.
 *
 * The feedback Worker records every admitted in-app report as a row in the
 * Supabase `feedback` table (supabase/schema.sql). This lists the unworked
 * ones newest-first — the report is the brief an agent session starts with —
 * and marks one worked so the list stays a queue.
 *
 *   npm run feedback:fetch                 # list unworked reports
 *   npm run feedback:fetch -- --json       # the same rows as JSON
 *   npm run feedback:fetch -- --mark <id>  # mark one report worked
 *
 * The table is service-role only (RLS on, no policies), so SUPABASE_SERVICE_ROLE_KEY
 * in .env (gitignored) is the only way in. build_snapshot is deliberately not
 * selected: it is up to 1 MiB of build JSON, noise in a queue. It rides along
 * as an attachment on the report's email, and a row can be fetched whole
 * from the table directly when a fix needs it.
 */
'use strict';

// Public — the same URL the web build and the Worker carry (wrangler.toml).
const SUPABASE_URL = 'https://utnqoueoiixygoqerfiw.supabase.co';
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

// The columns a brief needs; build_snapshot is left out on purpose (see above).
const COLUMNS =
  'id,created_at,type,description,global_name,account_id,user_name,build_context,diagnostics,status';

function fail(msg) {
  console.error(`fetch-feedback: ${msg}`);
  process.exit(1);
}

const argv = process.argv.slice(2);
let json = false;
let markId = null;
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === '--json') {
    json = true;
  } else if (argv[i] === '--mark') {
    markId = argv[i + 1];
    if (!markId || markId.startsWith('--')) fail('--mark needs a report id');
    i++;
  } else {
    fail(`Unrecognized argument: ${argv[i]} (known: --json, --mark <id>)`);
  }
}

const key = process.env.SUPABASE_SERVICE_ROLE_KEY;
if (!key) {
  fail(
    'SUPABASE_SERVICE_ROLE_KEY is not set. Add it to .env at the repo root ' +
      '(gitignored) and run via npm run feedback:fetch.',
  );
}

async function rest(pathname, init = {}) {
  const res = await fetch(`${SUPABASE_URL}/rest/v1/${pathname}`, {
    ...init,
    headers: {
      apikey: key,
      Authorization: `Bearer ${key}`,
      'Content-Type': 'application/json',
      ...init.headers,
    },
  });
  if (!res.ok) {
    console.error(`fetch-feedback: Supabase answered ${res.status}: ${await res.text()}`);
    process.exit(1);
  }
  return res;
}

function render(rows) {
  if (rows.length === 0) {
    console.log('No unworked reports.');
    return;
  }
  console.log(`${rows.length} unworked report${rows.length === 1 ? '' : 's'}, newest first:\n`);
  for (const r of rows) {
    console.log(`${r.id}  ${r.created_at}  ${r.type}`);
    const from = [r.global_name, r.user_name].filter(Boolean).join(' / ') || 'anonymous';
    console.log(`  from:  ${from}${r.account_id ? ` (account ${r.account_id})` : ''}`);
    if (r.build_context) {
      const b = r.build_context;
      console.log(
        `  build: ${b.archetype ?? '?'} ${b.level ?? '?'}, ` +
          `${b.primary ?? '?'}/${b.secondary ?? '?'}, ${b.powerCount ?? '?'} powers, ` +
          `${b.slotCount ?? '?'} slots`,
      );
    }
    console.log('  description:');
    for (const line of String(r.description).split('\n')) console.log(`    ${line}`);
    if (r.diagnostics) console.log(`  diagnostics: ${JSON.stringify(r.diagnostics)}`);
    console.log('');
  }
  console.log('Mark one worked:  npm run feedback:fetch -- --mark <id>');
}

(async () => {
  if (markId) {
    if (!UUID_RE.test(markId)) fail(`"${markId}" is not a report id (a UUID)`);
    const res = await rest(`feedback?id=eq.${markId}`, {
      method: 'PATCH',
      headers: { Prefer: 'return=representation' },
      body: JSON.stringify({ status: 'worked', worked_at: new Date().toISOString() }),
    });
    const updated = await res.json();
    if (updated.length === 0) fail(`No report with id ${markId}.`);
    console.log(`Marked worked: ${markId} (${updated[0].type}, ${updated[0].created_at})`);
    return;
  }
  const rows = await rest(`feedback?select=${COLUMNS}&status=eq.new&order=created_at.desc`).then(
    (r) => r.json(),
  );
  if (json) console.log(JSON.stringify(rows, null, 2));
  else render(rows);
})().catch((err) => fail(err.message));