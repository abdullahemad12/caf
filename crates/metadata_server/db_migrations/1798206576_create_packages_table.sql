-- migrate:up
CREATE TABLE packages (
  name    VARCHAR(256) PRIMARY KEY,
  version VARCHAR(50)  PRIMARY KEY,
  os      VARCHAR(50)  PRIMARY KEY,
  arch    VARCHAR(50)  PRIMARY KEY
);


-- migrate:down
DROP TABLE IF EXISTS packages;
