ALTER TABLE users ADD COLUMN snow TEXT NOT NULL DEFAULT 'auto'
    CHECK (snow IN ('auto', 'on', 'off'));
