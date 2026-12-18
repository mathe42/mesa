### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 3 (alt) und 3 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 9.17 | 5.68 | 0.62 |
| get_todo | mesa_inproc | 1.44 | 0.99 | 0.68 |
| get_todo | sqlite | 30.37 | 23.37 | 0.77 |
| open_todos_klein | mesa_socket | 45.55 | 29.13 | 0.64 |
| open_todos_klein | mesa_inproc | 26.90 | 16.63 | 0.62 |
| open_todos_klein | sqlite | 122.96 | 75.32 | 0.61 |
| open_todos_gross | mesa_socket | 248.63 | 165.50 | 0.67 |
| open_todos_gross | mesa_inproc | 143.37 | 83.70 | 0.58 |
| open_todos_gross | sqlite | 363.78 | 199.29 | 0.55 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 102093 | 183733 | 1.80 | 9.46 | 5.20 | 19.55 | 8.65 | 19.26 | 10.87 |
| get_todo | 1 | mesa_socket_nospin | 21556 | 38206 | 1.77 | 45.55 | 24.82 | 125.67 | 56.69 | 48.81 | 30.20 |
| get_todo | 1 | mesa_inproc | 517481 | 597177 | 1.15 | 1.61 | 1.41 | 4.14 | 2.81 | 1.89 | 1.64 |
| get_todo | 1 | sqlite | 33708 | 32838 | 0.97 | 28.53 | 30.59 | 72.70 | 50.81 | 29.20 | 30.37 |
| get_todo | 4 | mesa_socket | 432026 | 573301 | 1.33 | 8.65 | 6.74 | 18.05 | 12.01 | 18.28 | 13.88 |
| get_todo | 4 | mesa_socket_nospin | 55493 | 144694 | 2.61 | 63.88 | 25.83 | 154.87 | 52.35 | 75.60 | 32.24 |
| get_todo | 4 | mesa_inproc | 1951913 | 2353917 | 1.21 | 1.91 | 1.61 | 3.60 | 2.30 | 2.01 | 1.69 |
| get_todo | 4 | sqlite | 107092 | 157738 | 1.47 | 34.81 | 22.92 | 90.49 | 62.00 | 35.75 | 24.58 |
| get_todo | 8 | mesa_socket | 514432 | 683217 | 1.33 | 10.14 | 7.52 | 83.57 | 75.65 | 21.99 | 16.65 |
| get_todo | 8 | mesa_socket_nospin | 100947 | 240252 | 2.38 | 73.43 | 31.83 | 178.02 | 60.78 | 80.20 | 35.35 |
| get_todo | 8 | mesa_inproc | 2426906 | 4681733 | 1.93 | 3.01 | 1.61 | 4.62 | 2.30 | 3.22 | 1.67 |
| get_todo | 8 | sqlite | 185249 | 322620 | 1.74 | 36.23 | 22.25 | 157.98 | 73.43 | 38.09 | 23.44 |
| open_todos_klein | 1 | mesa_socket | 34820 | 34752 | 1.00 | 28.53 | 28.25 | 42.06 | 45.09 | 56.92 | 57.55 |
| open_todos_klein | 1 | mesa_socket_nospin | 13367 | 17905 | 1.34 | 70.56 | 48.83 | 136.08 | 121.97 | 76.72 | 62.25 |
| open_todos_klein | 1 | mesa_inproc | 35828 | 39032 | 1.09 | 26.61 | 23.85 | 62.62 | 42.48 | 27.55 | 25.62 |
| open_todos_klein | 1 | sqlite | 8284 | 13096 | 1.58 | 123.19 | 72.70 | 278.57 | 143.02 | 118.51 | 76.36 |
| open_todos_klein | 4 | mesa_socket | 120493 | 115494 | 0.96 | 31.83 | 33.13 | 61.39 | 66.47 | 65.68 | 68.48 |
| open_todos_klein | 4 | mesa_socket_nospin | 44381 | 67957 | 1.53 | 86.96 | 56.69 | 141.60 | 110.42 | 94.35 | 63.15 |
| open_todos_klein | 4 | mesa_inproc | 99148 | 123212 | 1.24 | 40.02 | 35.51 | 76.41 | 48.83 | 40.19 | 32.34 |
| open_todos_klein | 4 | sqlite | 19488 | 30515 | 1.57 | 198.61 | 124.42 | 406.58 | 265.05 | 202.31 | 129.37 |
| open_todos_klein | 8 | mesa_socket | 154687 | 149095 | 0.96 | 35.51 | 36.59 | 154.87 | 176.26 | 73.31 | 75.63 |
| open_todos_klein | 8 | mesa_socket_nospin | 52314 | 91781 | 1.75 | 145.90 | 84.40 | 289.88 | 154.87 | 154.01 | 87.30 |
| open_todos_klein | 8 | mesa_inproc | 116070 | 233261 | 2.01 | 67.14 | 35.87 | 147.35 | 50.81 | 66.72 | 34.14 |
| open_todos_klein | 8 | sqlite | 18977 | 27014 | 1.42 | 390.71 | 273.08 | 975.94 | 709.81 | 401.65 | 288.60 |
| open_todos_gross | 1 | mesa_socket | 3870 | 6014 | 1.55 | 249.69 | 157.98 | 379.22 | 289.88 | 374.07 | 278.25 |
| open_todos_gross | 1 | mesa_socket_nospin | 4106 | 6495 | 1.58 | 217.22 | 140.20 | 642.58 | 317.04 | 242.92 | 155.18 |
| open_todos_gross | 1 | mesa_inproc | 6707 | 7102 | 1.06 | 141.60 | 133.40 | 252.18 | 232.89 | 149.49 | 140.45 |
| open_todos_gross | 1 | sqlite | 2617 | 2188 | 0.84 | 350.21 | 458.14 | 799.83 | 947.24 | 376.15 | 443.98 |
| open_todos_gross | 4 | mesa_socket | 13792 | 18749 | 1.36 | 281.35 | 198.61 | 526.62 | 410.64 | 393.09 | 320.29 |
| open_todos_gross | 4 | mesa_socket_nospin | 11202 | 15723 | 1.40 | 323.41 | 254.71 | 724.07 | 476.74 | 354.48 | 255.89 |
| open_todos_gross | 4 | mesa_inproc | 15712 | 19386 | 1.23 | 259.83 | 221.58 | 481.51 | 287.01 | 249.44 | 204.31 |
| open_todos_gross | 4 | sqlite | 8359 | 12399 | 1.48 | 506.07 | 336.54 | 688.93 | 526.62 | 475.37 | 321.34 |
| open_todos_gross | 8 | mesa_socket | 21950 | 28899 | 1.32 | 317.04 | 252.18 | 947.24 | 553.48 | 406.54 | 362.43 |
| open_todos_gross | 8 | mesa_socket_nospin | 14563 | 23824 | 1.64 | 501.06 | 289.88 | 1264.10 | 937.86 | 517.20 | 293.13 |
| open_todos_gross | 8 | mesa_inproc | 23681 | 35798 | 1.51 | 313.90 | 228.30 | 799.83 | 386.84 | 320.18 | 217.93 |
| open_todos_gross | 8 | sqlite | 11030 | 14464 | 1.31 | 702.78 | 553.48 | 1239.19 | 901.27 | 708.17 | 540.09 |

### Schreiben (bench-stages, ADR 0020)

Median über die Läufe, µs je Transaktion mit synchronem Commit, im selben Prozess. Durchsatz neu / alt = alt / neu; die Schreibhypothese der Etappe verlangt mindestens 0,80.

| Reihe | alt | neu | Durchsatz neu / alt | |
| --- | ---: | ---: | ---: | --- |
| schreiben_add_todo | 780.8 | 499.8 | 1.56 | erfüllt |
| schreiben_delete_todo | 515.5 | 482.8 | 1.07 | erfüllt |
| schreiben_rename_todo | 519.6 | 476.6 | 1.09 | erfüllt |
| schreiben_set_done | 612.5 | 476.3 | 1.29 | erfüllt |

