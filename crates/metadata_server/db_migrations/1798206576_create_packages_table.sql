-- migrate:up
CREATE TABLE caf.packages (
  name    VARCHAR(256) NOT NULL,
  version VARCHAR(50)  NOT NULL,
  os      VARCHAR(50)  NOT NULL,
  arch    VARCHAR(50)  NOT NULL,
  sha256  VARCHAR(64)  NOT NULL,
  PRIMARY KEY          (name, version, os, arch)
);


-- migrate:down
DROP TABLE IF EXISTS caf.packages;
