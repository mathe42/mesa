### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 3 (alt) und 3 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 5.58 | 5.77 | 1.03 |
| get_todo | mesa_inproc | 0.91 | 1.08 | 1.19 |
| get_todo | sqlite | 20.11 | 19.74 | 0.98 |
| open_todos_klein | mesa_socket | 74.30 | 27.68 | 0.37 |
| open_todos_klein | mesa_inproc | 47.91 | 15.84 | 0.33 |
| open_todos_klein | sqlite | 73.48 | 77.29 | 1.05 |
| open_todos_gross | mesa_socket | 332.82 | 173.56 | 0.52 |
| open_todos_gross | mesa_inproc | 244.70 | 100.75 | 0.41 |
| open_todos_gross | sqlite | 207.16 | 205.82 | 0.99 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 166269 | 178307 | 1.07 | 5.75 | 5.31 | 10.04 | 9.09 | 12.03 | 11.19 |
| get_todo | 1 | mesa_socket_nospin | 39045 | 37676 | 0.96 | 25.07 | 25.07 | 53.41 | 57.83 | 31.04 | 31.08 |
| get_todo | 1 | mesa_inproc | 863960 | 958353 | 1.11 | 1.01 | 0.90 | 2.42 | 1.91 | 1.15 | 1.04 |
| get_todo | 1 | sqlite | 49217 | 52048 | 1.06 | 18.97 | 18.42 | 46.00 | 37.33 | 20.21 | 19.05 |
| get_todo | 4 | mesa_socket | 558236 | 474446 | 0.85 | 6.81 | 7.37 | 12.49 | 17.70 | 14.20 | 15.39 |
| get_todo | 4 | mesa_socket_nospin | 146196 | 143539 | 0.98 | 26.09 | 26.35 | 47.39 | 50.31 | 32.37 | 32.40 |
| get_todo | 4 | mesa_inproc | 3014811 | 3141282 | 1.04 | 1.21 | 1.21 | 2.00 | 1.81 | 1.32 | 1.27 |
| get_todo | 4 | sqlite | 152995 | 154787 | 1.01 | 23.85 | 23.62 | 57.26 | 56.13 | 25.64 | 25.07 |
| get_todo | 8 | mesa_socket | 657668 | 642665 | 0.98 | 7.90 | 8.06 | 74.90 | 74.90 | 17.18 | 17.46 |
| get_todo | 8 | mesa_socket_nospin | 236550 | 231545 | 0.98 | 32.15 | 33.13 | 58.41 | 60.78 | 36.31 | 36.56 |
| get_todo | 8 | mesa_inproc | 5230767 | 5457066 | 1.04 | 1.41 | 1.31 | 2.10 | 2.00 | 1.52 | 1.45 |
| get_todo | 8 | sqlite | 316980 | 314225 | 0.99 | 22.70 | 22.92 | 74.90 | 74.16 | 23.61 | 23.81 |
| open_todos_klein | 1 | mesa_socket | 12036 | 35143 | 2.92 | 73.43 | 28.25 | 162.77 | 42.91 | 154.27 | 56.84 |
| open_todos_klein | 1 | mesa_socket_nospin | 10468 | 22299 | 2.13 | 85.25 | 39.62 | 187.10 | 97.99 | 96.52 | 51.27 |
| open_todos_klein | 1 | mesa_inproc | 18341 | 58113 | 3.17 | 49.81 | 16.02 | 97.99 | 30.59 | 54.38 | 17.12 |
| open_todos_klein | 1 | sqlite | 12787 | 13532 | 1.06 | 71.98 | 71.98 | 169.38 | 150.32 | 76.78 | 73.32 |
| open_todos_klein | 4 | mesa_socket | 45325 | 114176 | 2.52 | 80.31 | 33.79 | 172.78 | 71.27 | 164.72 | 68.73 |
| open_todos_klein | 4 | mesa_socket_nospin | 42777 | 76293 | 1.78 | 89.60 | 51.32 | 154.87 | 83.57 | 99.41 | 57.17 |
| open_todos_klein | 4 | mesa_inproc | 65718 | 150830 | 2.30 | 59.58 | 26.09 | 91.40 | 39.62 | 60.59 | 26.38 |
| open_todos_klein | 4 | sqlite | 28397 | 29280 | 1.03 | 134.73 | 129.47 | 265.05 | 267.70 | 139.67 | 134.65 |
| open_todos_klein | 8 | mesa_socket | 54891 | 137144 | 2.50 | 109.33 | 38.08 | 682.11 | 176.26 | 197.02 | 79.71 |
| open_todos_klein | 8 | mesa_socket_nospin | 73624 | 125196 | 1.70 | 106.11 | 62.00 | 178.02 | 112.64 | 113.40 | 67.44 |
| open_todos_klein | 8 | mesa_inproc | 112602 | 256706 | 2.28 | 68.49 | 30.90 | 112.64 | 48.35 | 70.35 | 31.00 |
| open_todos_klein | 8 | sqlite | 29871 | 29416 | 0.98 | 249.69 | 252.18 | 599.34 | 623.68 | 262.49 | 265.83 |
| open_todos_gross | 1 | mesa_socket | 2744 | 5838 | 2.13 | 326.64 | 161.16 | 709.81 | 298.66 | 477.31 | 276.09 |
| open_todos_gross | 1 | mesa_socket_nospin | 3252 | 8007 | 2.46 | 284.17 | 117.21 | 611.39 | 244.77 | 310.52 | 131.53 |
| open_todos_gross | 1 | mesa_inproc | 3502 | 11156 | 3.19 | 252.18 | 84.40 | 593.41 | 154.87 | 283.27 | 89.87 |
| open_todos_gross | 1 | sqlite | 4881 | 4714 | 0.97 | 192.77 | 196.64 | 383.01 | 390.71 | 203.34 | 211.72 |
| open_todos_gross | 4 | mesa_socket | 9563 | 18864 | 1.97 | 398.57 | 200.60 | 716.90 | 364.42 | 532.33 | 318.87 |
| open_todos_gross | 4 | mesa_socket_nospin | 10467 | 20843 | 1.99 | 371.75 | 185.25 | 611.39 | 333.21 | 386.12 | 194.03 |
| open_todos_gross | 4 | mesa_inproc | 10764 | 24786 | 2.30 | 357.24 | 159.56 | 617.51 | 254.71 | 368.18 | 160.75 |
| open_todos_gross | 4 | sqlite | 12500 | 12287 | 0.98 | 333.21 | 336.54 | 506.07 | 526.62 | 317.27 | 323.64 |
| open_todos_gross | 8 | mesa_socket | 15674 | 26884 | 1.72 | 486.33 | 259.83 | 883.51 | 738.63 | 611.38 | 373.70 |
| open_todos_gross | 8 | mesa_socket_nospin | 16597 | 31311 | 1.89 | 467.35 | 235.22 | 746.01 | 516.25 | 483.37 | 247.92 |
| open_todos_gross | 8 | mesa_inproc | 17987 | 40512 | 2.25 | 423.09 | 188.97 | 784.07 | 406.58 | 434.30 | 190.59 |
| open_todos_gross | 8 | sqlite | 18342 | 17993 | 0.98 | 427.32 | 431.59 | 716.90 | 746.01 | 429.73 | 436.61 |

### Schreiben (bench-stages, ADR 0020)

Median über die Läufe, µs je Transaktion mit synchronem Commit, im selben Prozess. Durchsatz neu / alt = alt / neu; die Schreibhypothese der Etappe verlangt mindestens 0,80.

| Reihe | alt | neu | Durchsatz neu / alt | |
| --- | ---: | ---: | ---: | --- |
| schreiben_add_todo | 433.4 | 454.9 | 0.95 | erfüllt |
| schreiben_delete_todo | 399.8 | 396.3 | 1.01 | erfüllt |
| schreiben_rename_todo | 408.1 | 429.1 | 0.95 | erfüllt |
| schreiben_set_done | 490.9 | 427.5 | 1.15 | erfüllt |

