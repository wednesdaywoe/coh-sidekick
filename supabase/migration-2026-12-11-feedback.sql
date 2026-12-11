-- Migration, 2026-12-11 — feedback, so bug reports reach agent sessions whole.
--
-- Lifted verbatim from `schema.sql`, which is where it lives permanently; this
-- file exists so the change can be applied to a database that already carries
-- the rest, and is safe to delete once it has been. Run it whole in the SQL
-- editor, or with `supabase db query --linked`. Everything in it is
-- CREATE TABLE IF NOT EXISTS or a REVOKE, so re-running it replaces rather
-- than stacks.
--
-- Adds one table and touches nothing else: no existing table, function or
-- policy changes, so the app and the beta are unaffected.
--
-- The in-app feedback form already sends every report to the Worker as
-- structured data (type, description, build context, diagnostics, account);
-- the Worker flattens it into email today. This table keeps the structure, so
-- a session can pull the unworked reports and start with the report as its
-- brief instead of copy-pasting from an inbox. The email is unchanged.
--
-- Columns mirror the Worker's FeedbackPayload (feedback-worker/src/index.ts):
--   type, description, globalName, userId, userName, buildContext,
--   diagnostics, buildSnapshot. The payload's userAgent and timestamp are not
--   columns — diagnostics.env.userAgent carries the former and created_at the
--   latter. account_id is deliberately not a foreign key: feedback outlives
--   the account that sent it, and the id is not always an auth.users row (the
--   desktop client attaches no account).
CREATE TABLE IF NOT EXISTS feedback (
  id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  type           TEXT NOT NULL CHECK (type IN ('bug', 'suggestion', 'other')),
  description    TEXT NOT NULL,
  global_name    TEXT,
  account_id     UUID,
  user_name      TEXT,
  build_context  JSONB,
  diagnostics    JSONB,
  build_snapshot TEXT CHECK (build_snapshot IS NULL OR octet_length(build_snapshot) <= 1048576),
  status         TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'worked')),
  worked_at      TIMESTAMPTZ
);

-- RLS on with no policies = service role and the owner only, the same shape
-- build_views and rate_limits use. The Worker inserts each admitted report;
-- the pull script reads the unworked ones and marks them. Nobody else. The
-- REVOKE is belt and braces against a Supabase project's default privileges,
-- which give anon and authenticated ALL on new public tables.
ALTER TABLE feedback ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON public.feedback FROM anon, authenticated;
