### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 3 (alt) und 3 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 5.95 | 5.61 | 0.94 |
| get_todo | mesa_inproc | 1.15 | 0.89 | 0.77 |
| get_todo | sqlite | 19.93 | 19.54 | 0.98 |
| open_todos_klein | mesa_socket | 98.44 | 94.11 | 0.96 |
| open_todos_klein | mesa_inproc | 68.91 | 48.04 | 0.70 |
| open_todos_klein | sqlite | 135.63 | 128.50 | 0.95 |
| open_todos_gross | mesa_socket | 422.33 | 356.60 | 0.84 |
| open_todos_gross | mesa_inproc | 339.58 | 245.16 | 0.72 |
| open_todos_gross | sqlite | 516.77 | 489.91 | 0.95 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 138930 | 174981 | 1.26 | 6.41 | 5.42 | 14.08 | 8.73 | 14.00 | 11.41 |
| get_todo | 1 | mesa_socket_nospin | 38565 | 38282 | 0.99 | 24.82 | 25.07 | 56.69 | 55.57 | 29.85 | 30.27 |
| get_todo | 1 | mesa_inproc | 891654 | 1013071 | 1.14 | 1.01 | 0.90 | 2.30 | 1.71 | 1.11 | 0.98 |
| get_todo | 1 | sqlite | 51289 | 50553 | 0.99 | 18.60 | 18.42 | 45.09 | 39.23 | 19.50 | 19.10 |
| get_todo | 4 | mesa_socket | 455486 | 540931 | 1.19 | 8.31 | 7.01 | 18.42 | 13.00 | 17.39 | 14.70 |
| get_todo | 4 | mesa_socket_nospin | 128056 | 142432 | 1.11 | 29.40 | 26.61 | 55.57 | 48.35 | 35.49 | 33.02 |
| get_todo | 4 | mesa_inproc | 2669407 | 2545433 | 0.95 | 1.41 | 1.41 | 2.21 | 2.42 | 1.49 | 1.56 |
| get_todo | 4 | sqlite | 152468 | 156864 | 1.03 | 23.85 | 23.38 | 58.41 | 57.26 | 25.74 | 24.62 |
| get_todo | 8 | mesa_socket | 603597 | 687324 | 1.14 | 8.47 | 7.67 | 76.41 | 74.16 | 18.04 | 16.66 |
| get_todo | 8 | mesa_socket_nospin | 219596 | 235357 | 1.07 | 34.81 | 32.15 | 62.00 | 58.41 | 38.93 | 36.24 |
| get_todo | 8 | mesa_inproc | 4425675 | 4752750 | 1.07 | 1.61 | 1.50 | 2.30 | 2.30 | 1.72 | 1.66 |
| get_todo | 8 | sqlite | 318213 | 324687 | 1.02 | 22.47 | 22.25 | 74.90 | 71.98 | 23.60 | 23.37 |
| open_todos_klein | 1 | mesa_socket | 8948 | 11719 | 1.31 | 104.02 | 84.40 | 202.60 | 156.42 | 190.04 | 158.21 |
| open_todos_klein | 1 | mesa_socket_nospin | 9527 | 11573 | 1.21 | 95.11 | 80.31 | 204.63 | 162.77 | 107.43 | 89.78 |
| open_todos_klein | 1 | mesa_inproc | 11453 | 18986 | 1.66 | 82.74 | 48.83 | 176.26 | 95.11 | 85.49 | 52.26 |
| open_todos_klein | 1 | sqlite | 7415 | 8169 | 1.10 | 114.90 | 116.05 | 301.65 | 219.39 | 133.10 | 122.09 |
| open_todos_klein | 4 | mesa_socket | 42959 | 46960 | 1.09 | 91.40 | 78.73 | 167.70 | 156.42 | 173.37 | 162.93 |
| open_todos_klein | 4 | mesa_socket_nospin | 37181 | 42313 | 1.14 | 98.97 | 90.49 | 187.10 | 161.16 | 110.59 | 98.78 |
| open_todos_klein | 4 | mesa_inproc | 53364 | 64423 | 1.21 | 71.98 | 60.18 | 145.90 | 100.96 | 73.83 | 61.69 |
| open_todos_klein | 4 | sqlite | 19364 | 20773 | 1.07 | 198.61 | 185.25 | 360.82 | 343.30 | 205.22 | 190.30 |
| open_todos_klein | 8 | mesa_socket | 52091 | 55518 | 1.07 | 116.05 | 111.52 | 702.78 | 642.58 | 203.68 | 196.25 |
| open_todos_klein | 8 | mesa_socket_nospin | 59996 | 70586 | 1.18 | 126.92 | 108.24 | 257.25 | 198.61 | 133.95 | 116.43 |
| open_todos_klein | 8 | mesa_inproc | 101052 | 114421 | 1.13 | 75.65 | 67.81 | 145.90 | 111.52 | 76.54 | 69.39 |
| open_todos_klein | 8 | sqlite | 23922 | 24878 | 1.04 | 317.04 | 307.71 | 655.49 | 623.68 | 325.36 | 313.38 |
| open_todos_gross | 1 | mesa_socket | 1594 | 2828 | 1.77 | 553.48 | 329.91 | 1144.37 | 655.49 | 714.01 | 466.84 |
| open_todos_gross | 1 | mesa_socket_nospin | 2698 | 2914 | 1.08 | 313.90 | 304.67 | 799.83 | 709.81 | 374.51 | 343.17 |
| open_todos_gross | 1 | mesa_inproc | 2305 | 2947 | 1.28 | 435.91 | 265.05 | 746.01 | 975.94 | 430.45 | 328.67 |
| open_todos_gross | 1 | sqlite | 1692 | 2173 | 1.28 | 526.62 | 423.09 | 1179.04 | 892.34 | 589.59 | 457.83 |
| open_todos_gross | 4 | mesa_socket | 6208 | 9668 | 1.56 | 642.58 | 402.55 | 975.94 | 675.36 | 744.91 | 519.12 |
| open_todos_gross | 4 | mesa_socket_nospin | 7256 | 9911 | 1.37 | 531.89 | 386.84 | 919.38 | 662.05 | 553.72 | 405.68 |
| open_todos_gross | 4 | mesa_inproc | 7481 | 10699 | 1.43 | 431.59 | 364.42 | 1542.44 | 611.39 | 492.19 | 372.63 |
| open_todos_gross | 4 | sqlite | 4885 | 5096 | 1.04 | 807.83 | 791.91 | 1328.58 | 1226.92 | 813.50 | 780.74 |
| open_todos_gross | 8 | mesa_socket | 12567 | 15649 | 1.25 | 611.39 | 496.10 | 1056.81 | 849.03 | 679.51 | 615.32 |
| open_todos_gross | 8 | mesa_socket_nospin | 14160 | 16574 | 1.17 | 548.00 | 462.72 | 849.03 | 761.01 | 558.49 | 481.21 |
| open_todos_gross | 8 | mesa_inproc | 15285 | 19227 | 1.26 | 481.51 | 398.57 | 1099.72 | 738.63 | 491.77 | 407.92 |
| open_todos_gross | 8 | sqlite | 7129 | 7544 | 1.06 | 1088.83 | 1035.98 | 2017.83 | 1919.90 | 1093.87 | 1035.09 |

