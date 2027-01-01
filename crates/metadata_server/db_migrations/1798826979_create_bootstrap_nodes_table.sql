-- migrate:up
CREATE TABLE caf.bootstrap_nodes (
  protocol    VARCHAR(256)  NOT NULL,
  host_name   VARCHAR(2048) NOT NULL,
  port        INTEGER       NOT NULL,
  peer_id     VARCHAR(2048) NOT NULL,
  created_at  timestamptz   NOT NULL DEFAULT now(),
  PRIMARY     KEY          (protocol, host_name, port)
);


-- migrate:down
DROP TABLE IF EXISTS caf.bootstrap_nodes;
