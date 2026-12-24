-- migrate:up
CREATE TABLE items (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL
);

-- migrate:down
DROP TABLE IF EXISTS items;
