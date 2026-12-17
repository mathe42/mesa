-- get_todo for pgbench (ADR 0016, B6): the key by its number, exactly as
-- `postgres_keyed` in bench-load.
\set n random(1, :nkeys)
SELECT id, title, done, priority, due, created FROM todos WHERE id = (SELECT id FROM bench_keys_todo WHERE n = :n);
