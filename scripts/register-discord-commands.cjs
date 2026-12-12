#!/usr/bin/env node
/**
 * register-discord-commands.cjs — put the two feedback commands on the bot, guild-scoped. Run by hand.
 *
 * Registers, in one PUT (which replaces the guild's whole command list):
 *   - /feedback            slash command: a type choice (bug/suggestion/other) plus a description
 *   - report-to-sidekick   MESSAGE context menu: the message it is invoked on becomes the report
 * The Worker's /discord arm maps both onto the feedback table; see feedback-worker/src/index.ts.
 *
 * Guild-scoped on purpose (decision, discord-intake plan): registration is instant, and the bot
 * only ever lives in the owner's server. The bot token is read from DISCORD_BOT_TOKEN (.env,
 * gitignored) and never goes near the Worker — the Worker verifies signatures with the public
 * key alone.
 *
 * Who may report is gated to the guild's "Member" role (decision 2026-12-12): the Worker
 * re-checks member.roles against DISCORD_MEMBER_ROLE_ID, so everyone else is refused even if
 * they find a way to invoke the command. Discord's own per-command permissions — which would
 * also hide the commands from non-holders — need a Bearer token this script does not have; the
 * optional hiding is a one-time client step, noted on every run.
 *
 *   npm run discord:register              # register and print what landed
 *   npm run discord:register -- --dry-run # print the payload; register nothing
 */
'use strict';

const KNOWN_FLAGS = ['--dry-run'];

// An unknown flag is an error, never ignored — the repo's convention, and a typo'd
// --dryrun must not read as "not a dry run" and register for real.
const argv = process.argv.slice(2);
const unknown = argv.filter((a) => !KNOWN_FLAGS.includes(a));
if (unknown.length > 0) {
  console.error(
    `[discord-register] Unrecognized argument(s): ${unknown.join(' ')}\n` +
      `                     Known flags: ${KNOWN_FLAGS.join(', ')}\n` +
      `                     Refusing to run.`,
  );
  process.exit(1);
}
const DRY_RUN = argv.includes('--dry-run');

// The names must match what the Worker's mapDiscordCommand reads, character for
// character: it dispatches on data.name, so a renamed command here is a command
// the Worker answers with "I could not read that as a report".
const COMMANDS = [
  {
    name: 'feedback',
    description: 'Send a bug report or suggestion to the Sidekick planner',
    options: [
      {
        name: 'type',
        description: 'What kind of report is this?',
        type: 3, // STRING
        required: true,
        choices: [
          { name: 'Bug', value: 'bug' },
          { name: 'Suggestion', value: 'suggestion' },
          { name: 'Other', value: 'other' },
        ],
      },
      {
        name: 'description',
        description: 'What happened, or what would you like?',
        type: 3, // STRING
        required: true,
      },
    ],
  },
  {
    name: 'report-to-sidekick',
    type: 3, // MESSAGE context menu
  },
];

function requireEnv(name) {
  const value = process.env[name];
  if (!value) {
    throw new Error(`${name} is not set. Add it to .env (see feedback-worker/wrangler.toml's secrets list).`);
  }
  return value;
}

/** Snowflakes are numeric ids; a mangled one would 404 somewhere confusing. */
function requireSnowflake(name, value) {
  if (!/^\d{17,20}$/.test(value)) {
    throw new Error(`${name} does not look like a Discord snowflake (17-20 digits): ${JSON.stringify(value.slice(0, 8))}…`);
  }
  return value;
}

async function main() {
  const applicationId = requireSnowflake('DISCORD_APPLICATION_ID', requireEnv('DISCORD_APPLICATION_ID'));
  const guildId = requireSnowflake('DISCORD_GUILD_ID', requireEnv('DISCORD_GUILD_ID'));

  if (DRY_RUN) {
    console.log(`[discord-register] --dry-run: would PUT ${COMMANDS.length} commands to guild ${guildId}:`);
    console.log(JSON.stringify(COMMANDS, null, 2));
    return;
  }

  const token = requireEnv('DISCORD_BOT_TOKEN');
  const url = `https://discord.com/api/v10/applications/${applicationId}/guilds/${guildId}/commands`;
  const res = await fetch(url, {
    method: 'PUT',
    headers: {
      Authorization: `Bot ${token}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(COMMANDS),
  });

  if (!res.ok) {
    const body = await res.text().catch(() => '');
    throw new Error(`Discord answered ${res.status} ${res.statusText}: ${body.slice(0, 300)}`);
  }

  const registered = await res.json();
  for (const cmd of registered) {
    console.log(`[discord-register] registered ${cmd.type === 3 ? 'context menu' : 'slash'} /${cmd.name} (${cmd.id})`);
  }
  console.log(`[discord-register] ${registered.length} commands on guild ${guildId}.`);
  // The role gate is enforced by the Worker, which re-checks member.roles
  // against DISCORD_MEMBER_ROLE_ID (feedback-worker/wrangler.toml). Discord's
  // own per-command permissions — which would also hide the commands from
  // non-holders in the UI — cannot be edited with a bot token (Discord requires
  // a Bearer token from a user with Manage Guild + Manage Roles), so the
  // optional hiding step is done once in the client:
  //   Server Settings > Integrations > Sidekick Assistant > Manage,
  //   then deny @everyone and allow the Member role.
  console.log('[discord-register] note: to also hide the commands from non-Members, set that override in Server Settings > Integrations (bot tokens cannot edit command permissions).');
}

main().catch((err) => {
  console.error(`[discord-register] ${err.message}`);
  process.exit(1);
});