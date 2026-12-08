-- Migration, 2026-12-08 — vault portraits on saved builds (plan build-portraits).
--
-- Lifted verbatim from the end of `schema.sql`. Run it whole in the SQL editor;
-- safe to re-run. Run it BEFORE deploying get-build or shipping an app that asks
-- for portrait_url, or their reads fail on the missing column.

-- One new column, published like the rest: the view is rebuilt with it and
-- anon gets it in the column grant. Michiyo, who built the vault, okayed
-- showing vault portraits on saved builds (2026-12-06).
ALTER TABLE shared_builds ADD COLUMN IF NOT EXISTS portrait_url TEXT;
ALTER TABLE shared_builds DROP CONSTRAINT IF EXISTS shared_builds_portrait_url_check;
ALTER TABLE shared_builds ADD CONSTRAINT shared_builds_portrait_url_check
  CHECK (portrait_url IS NULL OR (
    starts_with(portrait_url, 'https://images-costumes.homecomingservers.com/')
    AND char_length(portrait_url) <= 512));

DROP VIEW IF EXISTS shared_builds_with_author;
CREATE VIEW shared_builds_with_author
WITH (security_invoker = on) AS
SELECT b.id,
       b.name,
       b.description,
       b.archetype,
       b.archetype_name,
       b.primary_set,
       b.primary_name,
       b.secondary_set,
       b.secondary_name,
       b.level,
       b.author_name,
       b.server,
       b.tags,
       b.build_json,
       b.created_at,
       b.updated_at,
       b.views,
       b.user_id,
       b.visibility,
       b.preview_image_path,
       b.preview_template_version,
       b.portrait_url,
       p.handle       AS author_handle,
       p.display_name AS author_display_name,
       p.avatar_url   AS author_avatar_url
FROM shared_builds b
LEFT JOIN profiles p ON p.user_id = b.user_id;

-- The full list again, so the last GRANT in this file is the whole story.
GRANT SELECT (
  id,
  name,
  description,
  archetype,
  archetype_name,
  primary_set,
  primary_name,
  secondary_set,
  secondary_name,
  level,
  author_name,
  server,
  tags,
  build_json,
  created_at,
  updated_at,
  views,
  user_id,
  visibility,
  preview_image_path,
  preview_template_version,
  portrait_url
) ON public.shared_builds TO anon, authenticated;
