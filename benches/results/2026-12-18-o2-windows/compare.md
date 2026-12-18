### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 3 (alt) und 3 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 9.56 | 9.21 | 0.96 |
| get_todo | mesa_inproc | 1.62 | 1.42 | 0.88 |
| get_todo | sqlite | 30.78 | 30.45 | 0.99 |
| open_todos_klein | mesa_socket | 154.55 | 132.46 | 0.86 |
| open_todos_klein | mesa_inproc | 108.35 | 79.84 | 0.74 |
| open_todos_klein | sqlite | 185.28 | 183.04 | 0.99 |
| open_todos_gross | mesa_socket | 643.88 | 529.67 | 0.82 |
| open_todos_gross | mesa_inproc | 515.42 | 428.52 | 0.83 |
| open_todos_gross | sqlite | 681.73 | 841.80 | 1.23 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 102368 | 98365 | 0.96 | 9.46 | 9.36 | 19.74 | 30.59 | 19.44 | 19.49 |
| get_todo | 1 | mesa_socket_nospin | 23381 | 20283 | 0.87 | 41.64 | 46.00 | 74.16 | 145.90 | 45.55 | 50.71 |
| get_todo | 1 | mesa_inproc | 505471 | 560502 | 1.11 | 1.71 | 1.61 | 3.33 | 3.01 | 1.96 | 1.77 |
| get_todo | 1 | sqlite | 32992 | 32583 | 0.99 | 29.11 | 30.59 | 56.69 | 48.35 | 29.28 | 30.61 |
| get_todo | 4 | mesa_socket | 378777 | 357416 | 0.94 | 10.14 | 10.44 | 22.70 | 30.29 | 20.87 | 21.76 |
| get_todo | 4 | mesa_socket_nospin | 88746 | 71008 | 0.80 | 45.09 | 51.83 | 69.17 | 140.20 | 47.16 | 59.96 |
| get_todo | 4 | mesa_inproc | 1895148 | 2086073 | 1.10 | 2.00 | 1.81 | 3.10 | 2.81 | 2.10 | 1.91 |
| get_todo | 4 | sqlite | 116815 | 116260 | 1.00 | 32.80 | 32.80 | 69.87 | 71.27 | 33.24 | 33.22 |
| get_todo | 8 | mesa_socket | 494556 | 430525 | 0.87 | 10.55 | 10.76 | 86.96 | 101.97 | 22.68 | 24.37 |
| get_todo | 8 | mesa_socket_nospin | 163239 | 164414 | 1.01 | 46.46 | 44.65 | 104.02 | 113.76 | 50.71 | 50.16 |
| get_todo | 8 | mesa_inproc | 3671589 | 4134219 | 1.13 | 2.10 | 1.81 | 2.92 | 2.52 | 2.16 | 1.93 |
| get_todo | 8 | sqlite | 233194 | 229360 | 0.98 | 30.29 | 29.69 | 112.64 | 125.67 | 31.44 | 31.05 |
| open_todos_klein | 1 | mesa_socket | 6300 | 5810 | 0.92 | 153.34 | 159.56 | 242.34 | 383.01 | 255.79 | 265.34 |
| open_todos_klein | 1 | mesa_socket_nospin | 6173 | 6707 | 1.09 | 154.87 | 143.02 | 247.21 | 232.89 | 165.79 | 152.98 |
| open_todos_klein | 1 | mesa_inproc | 10105 | 11028 | 1.09 | 93.24 | 83.57 | 157.98 | 147.35 | 98.70 | 90.20 |
| open_todos_klein | 1 | sqlite | 5183 | 4987 | 0.96 | 183.41 | 187.10 | 295.71 | 320.21 | 192.28 | 198.95 |
| open_todos_klein | 4 | mesa_socket | 26292 | 27143 | 1.03 | 147.35 | 141.60 | 247.21 | 278.57 | 244.75 | 243.20 |
| open_todos_klein | 4 | mesa_socket_nospin | 24241 | 26513 | 1.09 | 162.77 | 144.45 | 249.69 | 257.25 | 168.34 | 151.16 |
| open_todos_klein | 4 | mesa_inproc | 35759 | 45580 | 1.27 | 114.90 | 89.60 | 166.04 | 137.44 | 110.84 | 87.02 |
| open_todos_klein | 4 | sqlite | 14803 | 14420 | 0.97 | 267.70 | 275.81 | 402.55 | 431.59 | 268.97 | 274.13 |
| open_todos_klein | 8 | mesa_socket | 44524 | 38959 | 0.88 | 154.87 | 162.77 | 462.72 | 716.90 | 241.25 | 250.05 |
| open_todos_klein | 8 | mesa_socket_nospin | 48726 | 51159 | 1.05 | 164.40 | 148.83 | 249.69 | 298.66 | 164.71 | 154.83 |
| open_todos_klein | 8 | mesa_inproc | 69967 | 85288 | 1.22 | 113.76 | 91.40 | 200.60 | 161.16 | 111.99 | 91.05 |
| open_todos_klein | 8 | sqlite | 19664 | 19657 | 1.00 | 394.62 | 390.71 | 709.81 | 768.62 | 398.33 | 393.19 |
| open_todos_gross | 1 | mesa_socket | 1523 | 1563 | 1.03 | 629.92 | 623.68 | 995.56 | 1155.81 | 774.41 | 749.92 |
| open_todos_gross | 1 | mesa_socket_nospin | 1551 | 1873 | 1.21 | 617.51 | 511.13 | 966.28 | 807.83 | 644.61 | 535.25 |
| open_todos_gross | 1 | mesa_inproc | 1747 | 2100 | 1.20 | 521.41 | 444.67 | 975.94 | 791.91 | 566.29 | 476.23 |
| open_todos_gross | 1 | sqlite | 1393 | 1418 | 1.02 | 662.05 | 668.67 | 1202.74 | 1190.83 | 713.97 | 699.38 |
| open_todos_gross | 4 | mesa_socket | 5500 | 5843 | 1.06 | 724.07 | 662.05 | 956.71 | 1226.92 | 848.86 | 776.75 |
| open_todos_gross | 4 | mesa_socket_nospin | 5395 | 7066 | 1.31 | 731.31 | 564.61 | 1046.34 | 746.01 | 738.90 | 563.10 |
| open_todos_gross | 4 | mesa_inproc | 5799 | 7438 | 1.28 | 688.93 | 542.58 | 975.94 | 768.62 | 680.81 | 535.28 |
| open_todos_gross | 4 | sqlite | 4038 | 4013 | 0.99 | 1088.83 | 1078.05 | 1355.28 | 1341.86 | 983.25 | 993.39 |
| open_todos_gross | 8 | mesa_socket | 10452 | 9481 | 0.91 | 753.47 | 784.07 | 1088.83 | 1978.07 | 869.69 | 876.55 |
| open_todos_gross | 8 | mesa_socket_nospin | 9826 | 13559 | 1.38 | 791.91 | 587.54 | 1355.28 | 791.91 | 793.92 | 589.56 |
| open_todos_gross | 8 | mesa_inproc | 11378 | 14098 | 1.24 | 688.93 | 553.48 | 1067.37 | 975.94 | 686.56 | 539.34 |
| open_todos_gross | 8 | sqlite | 6605 | 6488 | 0.98 | 1239.19 | 1239.19 | 1605.07 | 2058.39 | 1198.44 | 1208.47 |

