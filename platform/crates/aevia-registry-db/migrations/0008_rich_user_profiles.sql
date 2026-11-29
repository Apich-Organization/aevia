-- Rich multi-dimensional publisher profile fields: status, Markdown about,
-- location, public contact email, and custom personal/social links.

ALTER TABLE publishers
    ADD COLUMN status_text TEXT,
    ADD COLUMN about TEXT,
    ADD COLUMN location TEXT,
    ADD COLUMN public_email TEXT,
    ADD COLUMN social_links JSONB NOT NULL DEFAULT '[]'::jsonb;
