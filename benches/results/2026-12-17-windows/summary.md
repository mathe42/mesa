### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median und Spannweite über 3 Läufe, in µs.

| Fall | System | Median | Spannweite |
| --- | --- | ---: | ---: |
| get_todo | mesa_socket | 22.50 | 19.67 – 23.98 |
| get_todo | mesa_inproc | 1.33 | 1.27 – 1.46 |
| get_todo | sqlite | 12.13 | 10.92 – 19.24 |
| open_todos_klein | mesa_socket | 101.39 | 93.06 – 101.39 |
| open_todos_klein | mesa_inproc | 62.27 | 58.78 – 75.98 |
| open_todos_klein | sqlite | 97.58 | 92.60 – 112.07 |
| open_todos_gross | mesa_socket | 375.49 | 372.10 – 392.81 |
| open_todos_gross | mesa_inproc | 312.66 | 311.06 – 316.89 |
| open_todos_gross | sqlite | 386.64 | 376.72 – 398.78 |

Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):

| Fall | System | Verhältnis |
| --- | --- | ---: |
| get_todo | mesa_inproc | 0.06 |
| get_todo | sqlite | 0.54 |
| open_todos_klein | mesa_inproc | 0.61 |
| open_todos_klein | sqlite | 0.96 |
| open_todos_gross | mesa_inproc | 0.83 |
| open_todos_gross | sqlite | 1.03 |

### Durchsatz und Perzentile (bench-load, pgbench)

Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. pgbench meldet keine Perzentile.

| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 50346 | 40699 – 52372 | 18.42 | 40.02 |
| get_todo | 1 | mesa_inproc | 707086 | 702544 – 712435 | 1.31 | 2.21 |
| get_todo | 1 | sqlite | 52284 | 52229 – 87568 | 18.23 | 31.52 |
| get_todo | 4 | mesa_socket | 112230 | 111980 – 133362 | 34.13 | 50.81 |
| get_todo | 4 | mesa_inproc | 1686829 | 1607587 – 1917831 | 2.30 | 3.23 |
| get_todo | 4 | sqlite | 138937 | 136718 – 168428 | 26.61 | 60.78 |
| get_todo | 8 | mesa_socket | 178314 | 176342 – 180743 | 43.33 | 63.88 |
| get_todo | 8 | mesa_inproc | 2650106 | 2010986 – 2854870 | 2.92 | 4.14 |
| get_todo | 8 | sqlite | 260524 | 248841 – 265529 | 28.25 | 85.25 |
| open_todos_klein | 1 | mesa_socket | 9045 | 7156 – 10059 | 99.96 | 235.22 |
| open_todos_klein | 1 | mesa_inproc | 15966 | 13157 – 16415 | 58.99 | 129.47 |
| open_todos_klein | 1 | sqlite | 8747 | 8616 – 10148 | 111.52 | 178.02 |
| open_todos_klein | 4 | mesa_socket | 29077 | 28010 – 30639 | 134.73 | 219.39 |
| open_todos_klein | 4 | mesa_inproc | 45749 | 30897 – 54801 | 87.83 | 119.57 |
| open_todos_klein | 4 | sqlite | 20084 | 19438 – 22146 | 196.64 | 313.90 |
| open_todos_klein | 8 | mesa_socket | 41749 | 40525 – 44375 | 190.86 | 254.71 |
| open_todos_klein | 8 | mesa_inproc | 69085 | 46435 – 73997 | 116.05 | 161.16 |
| open_todos_klein | 8 | sqlite | 22091 | 21594 – 22245 | 353.71 | 629.92 |
| open_todos_gross | 1 | mesa_socket | 2578 | 2464 – 2705 | 360.82 | 702.78 |
| open_todos_gross | 1 | mesa_inproc | 3172 | 2788 – 3216 | 304.67 | 462.72 |
| open_todos_gross | 1 | sqlite | 2503 | 2346 – 2551 | 390.71 | 617.51 |
| open_todos_gross | 4 | mesa_socket | 6517 | 5980 – 7736 | 593.41 | 956.71 |
| open_todos_gross | 4 | mesa_inproc | 7503 | 7041 – 9080 | 526.62 | 768.62 |
| open_todos_gross | 4 | sqlite | 5390 | 5354 – 6206 | 799.83 | 975.94 |
| open_todos_gross | 8 | mesa_socket | 9944 | 9282 – 10232 | 784.07 | 1202.74 |
| open_todos_gross | 8 | mesa_inproc | 11315 | 10850 – 12794 | 702.78 | 1088.83 |
| open_todos_gross | 8 | sqlite | 7332 | 7205 – 7361 | 1144.37 | 1368.83 |

Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| get_todo | 1 | mesa_inproc | 0.07 |
| get_todo | 1 | sqlite | 0.96 |
| get_todo | 4 | mesa_inproc | 0.07 |
| get_todo | 4 | sqlite | 0.81 |
| get_todo | 8 | mesa_inproc | 0.07 |
| get_todo | 8 | sqlite | 0.68 |
| open_todos_klein | 1 | mesa_inproc | 0.57 |
| open_todos_klein | 1 | sqlite | 1.03 |
| open_todos_klein | 4 | mesa_inproc | 0.64 |
| open_todos_klein | 4 | sqlite | 1.45 |
| open_todos_klein | 8 | mesa_inproc | 0.60 |
| open_todos_klein | 8 | sqlite | 1.89 |
| open_todos_gross | 1 | mesa_inproc | 0.81 |
| open_todos_gross | 1 | sqlite | 1.03 |
| open_todos_gross | 4 | mesa_inproc | 0.87 |
| open_todos_gross | 4 | sqlite | 1.21 |
| open_todos_gross | 8 | mesa_inproc | 0.88 |
| open_todos_gross | 8 | sqlite | 1.36 |

