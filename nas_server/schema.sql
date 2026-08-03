CREATE TABLE IF NOT EXISTS "Users" (
    "Id"           uuid                     NOT NULL,
    "Email"        character varying(254)   NOT NULL,
    "PasswordHash" bytea                    NOT NULL,
    "FullName"     character varying(50)    NULL,
    "EmailVerifiedAt" timestamp with time zone NOT NULL,
    "TokenVersion" integer                  NOT NULL DEFAULT 0,
    "CreatedAt"    timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT "PK_Users" PRIMARY KEY ("Id"),
    CONSTRAINT "CK_Users_TokenVersion" CHECK ("TokenVersion" >= 0)
);

CREATE UNIQUE INDEX IF NOT EXISTS "IX_Users_Email_Lower"
    ON "Users" (lower("Email"));

CREATE TABLE IF NOT EXISTS "RefreshTokens" (
    "Id"        uuid                     NOT NULL,
    "TokenHash" character varying(64)    NOT NULL,
    "UserId"    uuid                     NOT NULL,
    "TokenVersion" integer               NOT NULL,
    "ExpiresAt" timestamp with time zone NOT NULL,
    "IsRevoked" boolean                  NOT NULL DEFAULT FALSE,
    "CreatedAt" timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT "PK_RefreshTokens" PRIMARY KEY ("Id"),
    CONSTRAINT "FK_RefreshTokens_Users_UserId"
        FOREIGN KEY ("UserId") REFERENCES "Users" ("Id") ON DELETE CASCADE,
    CONSTRAINT "CK_RefreshTokens_TokenVersion" CHECK ("TokenVersion" >= 0)
);

CREATE UNIQUE INDEX IF NOT EXISTS "IX_RefreshTokens_TokenHash"
    ON "RefreshTokens" ("TokenHash");
CREATE INDEX IF NOT EXISTS "IX_RefreshTokens_UserId"
    ON "RefreshTokens" ("UserId");

CREATE TABLE IF NOT EXISTS "EmailVerificationChallenges" (
    "Id"           uuid                     NOT NULL,
    "Purpose"      character varying(32)    NOT NULL,
    "Email"        character varying(254)   NOT NULL,
    "UserId"       uuid                     NULL,
    "CodeMac"      bytea                    NOT NULL,
    "ExpiresAt"    timestamp with time zone NOT NULL,
    "AttemptCount" integer                  NOT NULL DEFAULT 0,
    "ConsumedAt"   timestamp with time zone NULL,
    "CreatedAt"    timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT "PK_EmailVerificationChallenges" PRIMARY KEY ("Id"),
    CONSTRAINT "FK_EmailVerificationChallenges_Users_UserId"
        FOREIGN KEY ("UserId") REFERENCES "Users" ("Id") ON DELETE CASCADE,
    CONSTRAINT "CK_EmailVerificationChallenges_Purpose"
        CHECK ("Purpose" IN ('register', 'login', 'password_reset', 'email_change')),
    CONSTRAINT "CK_EmailVerificationChallenges_CodeMac"
        CHECK (octet_length("CodeMac") = 32),
    CONSTRAINT "CK_EmailVerificationChallenges_AttemptCount"
        CHECK ("AttemptCount" >= 0)
);

CREATE INDEX IF NOT EXISTS "IX_EmailVerificationChallenges_EmailPurposeCreated"
    ON "EmailVerificationChallenges" ("Email", "Purpose", "CreatedAt" DESC);
CREATE INDEX IF NOT EXISTS "IX_EmailVerificationChallenges_UserId"
    ON "EmailVerificationChallenges" ("UserId") WHERE "UserId" IS NOT NULL;
CREATE INDEX IF NOT EXISTS "IX_EmailVerificationChallenges_ExpiresAt"
    ON "EmailVerificationChallenges" ("ExpiresAt");
