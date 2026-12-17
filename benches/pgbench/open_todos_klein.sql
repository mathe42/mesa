-- open_todos on a list with 100 todos for pgbench (ADR 0016, B6).
\set n random(1, :nkeys)
SELECT id, title, done, priority, due, created FROM todos WHERE list_id = (SELECT id FROM bench_keys_small WHERE n = :n) AND done = false ORDER BY created LIMIT 501;
