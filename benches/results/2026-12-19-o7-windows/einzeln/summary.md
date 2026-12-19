# Einzelner Schreiber: Standardgrenze gegen --group-max 1 (Windows)

4 Paare, Reihenfolge abwechselnd (Paar 1 und 3: Standard zuerst, Paar 2 und 4: `--group-max 1` zuerst), je `bench-load --write --size full --clients 1 --systems mesa_inproc,mesa_socket`, Aufwärmen 5 s, gezählt 10 s. Transaktionen/s, Median der 4 Läufe.

| System | Fall | Standard | --group-max 1 | Verhältnis |
| --- | --- | ---: | ---: | ---: |
| mesa_inproc | add_todo | 2133.5 | 2004 | 1.06 |
| mesa_inproc | set_done | 1943.5 | 2105 | 0.92 |
| mesa_inproc | rename_todo | 2036.5 | 2047.5 | 0.99 |
| mesa_inproc | delete_todo | 2179 | 1976 | 1.10 |
| mesa_socket | add_todo | 2015 | 1932.5 | 1.04 |
| mesa_socket | set_done | 2036.5 | 1905 | 1.07 |
| mesa_socket | rename_todo | 1977 | 2065.5 | 0.96 |
| mesa_socket | delete_todo | 2044.5 | 2038 | 1.00 |
