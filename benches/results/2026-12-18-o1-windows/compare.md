### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 3 (alt) und 3 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 48.73 | 9.57 | 0.20 |
| get_todo | mesa_inproc | 2.98 | 1.50 | 0.50 |
| get_todo | sqlite | 30.17 | 29.63 | 0.98 |
| open_todos_klein | mesa_socket | 196.50 | 149.93 | 0.76 |
| open_todos_klein | mesa_inproc | 115.38 | 88.01 | 0.76 |
| open_todos_klein | sqlite | 208.86 | 175.33 | 0.84 |
| open_todos_gross | mesa_socket | 746.91 | 603.61 | 0.81 |
| open_todos_gross | mesa_inproc | 602.14 | 491.81 | 0.82 |
| open_todos_gross | sqlite | 1000.62 | 642.77 | 0.64 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 20660 | 81369 | 3.94 | 46.46 | 10.24 | 80.31 | 29.11 | 51.06 | 21.70 |
| get_todo | 1 | mesa_socket_nospin | 20660 | 23144 | 1.12 | 46.46 | 41.23 | 80.31 | 72.70 | 51.06 | 45.46 |
| get_todo | 1 | mesa_inproc | 307444 | 444411 | 1.45 | 2.62 | 2.10 | 8.14 | 3.60 | 3.23 | 2.23 |
| get_todo | 1 | sqlite | 30708 | 33096 | 1.08 | 30.90 | 30.29 | 75.65 | 47.87 | 31.89 | 30.14 |
| get_todo | 4 | mesa_socket | 69188 | 365599 | 5.28 | 52.35 | 10.76 | 121.97 | 21.81 | 59.47 | 21.77 |
| get_todo | 4 | mesa_socket_nospin | 69188 | 88498 | 1.28 | 52.35 | 44.65 | 121.97 | 71.98 | 59.47 | 47.23 |
| get_todo | 4 | mesa_inproc | 945883 | 1961339 | 2.07 | 3.71 | 2.00 | 8.14 | 2.92 | 4.09 | 2.03 |
| get_todo | 4 | sqlite | 63236 | 112978 | 1.79 | 55.02 | 33.13 | 198.61 | 77.17 | 58.52 | 34.23 |
| get_todo | 8 | mesa_socket | 119294 | 479804 | 4.02 | 63.88 | 10.76 | 166.04 | 88.71 | 65.99 | 23.25 |
| get_todo | 8 | mesa_socket_nospin | 119294 | 174855 | 1.47 | 63.88 | 44.21 | 166.04 | 81.11 | 65.99 | 45.62 |
| get_todo | 8 | mesa_inproc | 1522886 | 1772878 | 1.16 | 4.71 | 3.82 | 9.46 | 6.74 | 5.07 | 3.93 |
| get_todo | 8 | sqlite | 119119 | 213657 | 1.79 | 48.83 | 31.52 | 336.54 | 133.40 | 53.89 | 33.26 |
| open_todos_klein | 1 | mesa_socket | 5421 | 6470 | 1.19 | 176.26 | 151.82 | 287.01 | 232.89 | 187.82 | 251.68 |
| open_todos_klein | 1 | mesa_socket_nospin | 5421 | 6692 | 1.23 | 176.26 | 144.45 | 287.01 | 219.39 | 187.82 | 151.26 |
| open_todos_klein | 1 | mesa_inproc | 8351 | 8421 | 1.01 | 112.64 | 108.24 | 210.83 | 192.77 | 118.81 | 118.04 |
| open_todos_klein | 1 | sqlite | 4569 | 5280 | 1.16 | 206.68 | 179.80 | 379.22 | 310.79 | 217.71 | 188.42 |
| open_todos_klein | 4 | mesa_socket | 15539 | 26730 | 1.72 | 230.58 | 144.45 | 575.96 | 237.57 | 251.03 | 246.10 |
| open_todos_klein | 4 | mesa_socket_nospin | 15539 | 25206 | 1.62 | 230.58 | 157.98 | 575.96 | 223.80 | 251.03 | 160.99 |
| open_todos_klein | 4 | mesa_inproc | 24456 | 36549 | 1.49 | 143.02 | 111.52 | 414.75 | 172.78 | 158.98 | 108.66 |
| open_todos_klein | 4 | sqlite | 12512 | 14847 | 1.19 | 295.71 | 267.70 | 824.06 | 410.64 | 307.40 | 267.13 |
| open_todos_klein | 8 | mesa_socket | 16506 | 37059 | 2.25 | 390.71 | 169.38 | 2163.39 | 738.63 | 377.22 | 258.09 |
| open_todos_klein | 8 | mesa_socket_nospin | 16506 | 32092 | 1.94 | 390.71 | 221.58 | 2163.39 | 776.31 | 377.22 | 227.28 |
| open_todos_klein | 8 | mesa_inproc | 33460 | 53994 | 1.61 | 212.94 | 140.20 | 738.63 | 323.41 | 217.26 | 144.30 |
| open_todos_klein | 8 | sqlite | 12468 | 18612 | 1.49 | 564.61 | 414.75 | 1863.43 | 857.52 | 592.00 | 416.80 |
| open_todos_gross | 1 | mesa_socket | 1200 | 1577 | 1.31 | 776.31 | 605.34 | 1621.12 | 937.86 | 816.20 | 752.77 |
| open_todos_gross | 1 | mesa_socket_nospin | 1200 | 1504 | 1.25 | 776.31 | 617.51 | 1621.12 | 1214.77 | 816.20 | 668.50 |
| open_todos_gross | 1 | mesa_inproc | 1248 | 1832 | 1.47 | 761.01 | 491.19 | 1355.28 | 1015.57 | 797.11 | 540.02 |
| open_todos_gross | 1 | sqlite | 1136 | 1422 | 1.25 | 815.90 | 642.58 | 1497.07 | 1315.42 | 878.25 | 697.58 |
| open_todos_gross | 4 | mesa_socket | 3844 | 5412 | 1.41 | 937.86 | 731.31 | 2437.76 | 995.56 | 1019.36 | 854.98 |
| open_todos_gross | 4 | mesa_socket_nospin | 3844 | 4966 | 1.29 | 937.86 | 784.07 | 2437.76 | 1289.50 | 1019.36 | 800.07 |
| open_todos_gross | 4 | mesa_inproc | 3261 | 5858 | 1.80 | 1099.72 | 688.93 | 2296.48 | 956.71 | 1142.77 | 679.21 |
| open_todos_gross | 4 | sqlite | 3418 | 4141 | 1.21 | 1155.81 | 1056.81 | 2366.06 | 1315.42 | 1152.41 | 960.73 |
| open_todos_gross | 8 | mesa_socket | 5191 | 9889 | 1.91 | 1497.07 | 776.31 | 2666.14 | 1368.83 | 1490.63 | 904.78 |
| open_todos_gross | 8 | mesa_socket_nospin | 5191 | 5336 | 1.03 | 1497.07 | 1315.42 | 2666.14 | 4255.86 | 1490.63 | 1291.76 |
| open_todos_gross | 8 | mesa_inproc | 5632 | 9918 | 1.76 | 1355.28 | 753.47 | 3253.20 | 1686.94 | 1317.80 | 781.55 |
| open_todos_gross | 8 | sqlite | 3892 | 6527 | 1.68 | 1844.98 | 1214.77 | 6211.54 | 3285.73 | 1849.84 | 1172.06 |

### Abnahme von O1 (ADR 0017)

- Socket, get_todo, 1 Client: p50 mit aktivem Warten 10.24 µs = 24.8 % der blockierenden Variante (41.23 µs), Grenze 20 %: **verfehlt**
- Socket ohne aktives Warten, get_todo, 1 Client: p50 neu / alt = 0.89, verlangt ≤ 0.90: **erfüllt**
- Socket mit aktivem Warten, get_todo, 8 Clients: Durchsatz neu / alt = 4.02, p99 neu / alt = 0.53 (verlangt ≥ 1 und ≤ 2): **erfüllt**
- Socket mit aktivem Warten, open_todos_klein, 8 Clients: Durchsatz neu / alt = 2.25, p99 neu / alt = 0.34 (verlangt ≥ 1 und ≤ 2): **erfüllt**
- Socket mit aktivem Warten, open_todos_gross, 8 Clients: Durchsatz neu / alt = 1.91, p99 neu / alt = 0.51 (verlangt ≥ 1 und ≤ 2): **erfüllt**
- Socket, open_todos_gross, 1 Client: Durchsatz neu / alt = 1.31, verlangt ≥ 1.05: **erfüllt**
- Vergleichsgröße SQLite (unverändert), get_todo, 1 Client: Durchsatz neu / alt = 1.08 (Abweichung von 1 zeigt die Drift der Sitzung)
