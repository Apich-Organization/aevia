-- Cross-provider identity linking (GitHub <-> ORCID), FIDO2 passkeys,
-- and publisher profile metadata.

ALTER TABLE publishers
    ADD COLUMN bio TEXT,
    ADD COLUMN affiliation TEXT,
    ADD COLUMN website TEXT,
    ADD COLUMN github_login TEXT,
    ADD COLUMN orcid_id TEXT;

UPDATE publishers
    SET orcid_id = handle
    WHERE kind = 'orcid' AND orcid_id IS NULL;

UPDATE publishers
    SET github_login = handle
    WHERE kind = 'github' AND github_login IS NULL;

ALTER TABLE publishers
    DROP CONSTRAINT publishers_github_identity_check;

ALTER TABLE publishers
    ADD CONSTRAINT publishers_github_identity_check
        CHECK (github_id IS NULL OR (github_id > 0 AND kind IN ('github', 'github-org', 'orcid')));

CREATE UNIQUE INDEX publishers_user_github_id_key
    ON publishers (github_id)
    WHERE kind IN ('github', 'orcid') AND github_id IS NOT NULL;

CREATE UNIQUE INDEX publishers_orcid_id_key
    ON publishers (orcid_id)
    WHERE orcid_id IS NOT NULL;

ALTER TABLE oauth_states
    ADD COLUMN link_publisher_id BIGINT REFERENCES publishers (id) ON DELETE CASCADE;

CREATE TABLE passkeys (
    id BIGSERIAL PRIMARY KEY,
    publisher_id BIGINT NOT NULL REFERENCES publishers (id) ON DELETE CASCADE,
    credential_id BYTEA NOT NULL UNIQUE,
    cose_alg INT NOT NULL,
    public_key_cbor BYTEA NOT NULL,
    sign_count BIGINT NOT NULL DEFAULT 0,
    transports TEXT[] NOT NULL DEFAULT '{}',
    label TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ
);

CREATE INDEX passkeys_publisher ON passkeys (publisher_id);

CREATE TABLE webauthn_challenges (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('register', 'login')),
    challenge TEXT NOT NULL,
    publisher_id BIGINT REFERENCES publishers (id) ON DELETE CASCADE,
    redirect TEXT NOT NULL DEFAULT '/account',
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX webauthn_challenges_expiry ON webauthn_challenges (expires_at);
