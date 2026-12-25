-- migrate:up
ALTER TABLE caf.packages
  ADD COLUMN created_at timestamptz NOT NULL DEFAULT now();

-- migrate:down
ALTER TABLE caf.packages
  DROP COLUMN IF EXISTS created_at;
