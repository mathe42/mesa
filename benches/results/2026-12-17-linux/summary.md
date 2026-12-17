### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median und Spannweite über 3 Läufe, in µs.

| Fall | System | Median | Spannweite |
| --- | --- | ---: | ---: |
| get_todo | mesa_socket | 64.00 | 62.12 – 64.40 |
| get_todo | mesa_inproc | 0.91 | 0.91 – 0.95 |
| get_todo | sqlite | 3.78 | 3.68 – 3.90 |
| get_todo | postgres | 118.14 | 116.08 – 120.67 |
| open_todos_klein | mesa_socket | 175.91 | 171.26 – 177.84 |
| open_todos_klein | mesa_inproc | 52.67 | 50.82 – 54.71 |
| open_todos_klein | sqlite | 74.31 | 73.56 – 74.34 |
| open_todos_klein | postgres | 222.76 | 220.46 – 226.43 |
| open_todos_gross | mesa_socket | 476.58 | 469.84 – 490.94 |
| open_todos_gross | mesa_inproc | 317.33 | 314.29 – 333.73 |
| open_todos_gross | sqlite | 363.78 | 342.29 – 380.45 |
| open_todos_gross | postgres | 901.14 | 836.71 – 1077.41 |

Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):

| Fall | System | Verhältnis |
| --- | --- | ---: |
| get_todo | mesa_inproc | 0.01 |
| get_todo | sqlite | 0.06 |
| get_todo | postgres | 1.85 |
| open_todos_klein | mesa_inproc | 0.30 |
| open_todos_klein | sqlite | 0.42 |
| open_todos_klein | postgres | 1.27 |
| open_todos_gross | mesa_inproc | 0.67 |
| open_todos_gross | sqlite | 0.76 |
| open_todos_gross | postgres | 1.89 |

### Durchsatz und Perzentile (bench-load, pgbench)

Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. pgbench meldet keine Perzentile.

| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 14875 | 14171 – 16127 | 62.00 | 141.60 |
| get_todo | 1 | mesa_inproc | 895814 | 880891 – 907774 | 1.00 | 2.00 |
| get_todo | 1 | sqlite | 259516 | 256607 – 263769 | 3.64 | 5.36 |
| get_todo | 1 | postgres | 8167 | 7537 – 8234 | 117.21 | 198.61 |
| get_todo | 1 | postgres_keyed | 7617 | 7176 – 7780 | 125.67 | 206.68 |
| get_todo | 1 | pgbench | 8656 | 8593 – 9174 | – | – |
| get_todo | 4 | mesa_socket | 36163 | 34939 – 40592 | 105.06 | 202.60 |
| get_todo | 4 | mesa_inproc | 2676115 | 2598297 – 2730851 | 1.29 | 2.30 |
| get_todo | 4 | sqlite | 794062 | 752394 – 819856 | 2.59 | 81.92 |
| get_todo | 4 | postgres | 19621 | 18402 – 20947 | 202.60 | 262.42 |
| get_todo | 4 | postgres_keyed | 17662 | 16572 – 18495 | 221.58 | 326.64 |
| get_todo | 4 | pgbench | 23094 | 22727 – 23945 | – | – |
| get_todo | 8 | mesa_socket | 109810 | 108266 – 129636 | 54.48 | 198.61 |
| get_todo | 8 | mesa_inproc | 3580978 | 3499450 – 3946890 | 2.15 | 3.29 |
| get_todo | 8 | sqlite | 1506135 | 1424431 – 1563446 | 4.06 | 42.91 |
| get_todo | 8 | postgres | 42245 | 36468 – 46629 | 183.41 | 440.26 |
| get_todo | 8 | postgres_keyed | 41910 | 34618 – 42881 | 188.97 | 390.71 |
| get_todo | 8 | pgbench | 46636 | 46204 – 47424 | – | – |
| open_todos_klein | 1 | mesa_socket | 5610 | 5571 – 5757 | 171.07 | 278.57 |
| open_todos_klein | 1 | mesa_inproc | 19501 | 18362 – 19597 | 49.32 | 77.95 |
| open_todos_klein | 1 | sqlite | 12329 | 12320 – 12363 | 75.65 | 137.44 |
| open_todos_klein | 1 | postgres | 3765 | 3631 – 3886 | 249.69 | 431.59 |
| open_todos_klein | 1 | postgres_keyed | 4243 | 4223 – 4326 | 221.58 | 371.75 |
| open_todos_klein | 1 | pgbench | 5380 | 5149 – 5415 | – | – |
| open_todos_klein | 4 | mesa_socket | 14075 | 13947 – 16103 | 278.57 | 375.47 |
| open_todos_klein | 4 | mesa_inproc | 55178 | 53740 – 55957 | 67.81 | 124.42 |
| open_todos_klein | 4 | sqlite | 25494 | 23620 – 26304 | 137.44 | 333.21 |
| open_todos_klein | 4 | postgres | 9734 | 9069 – 10064 | 398.57 | 617.51 |
| open_todos_klein | 4 | postgres_keyed | 11430 | 11201 – 11716 | 339.91 | 476.74 |
| open_todos_klein | 4 | pgbench | 13629 | 13190 – 13876 | – | – |
| open_todos_klein | 8 | mesa_socket | 27428 | 24792 – 32338 | 289.88 | 611.39 |
| open_todos_klein | 8 | mesa_inproc | 86885 | 83365 – 90976 | 96.06 | 140.20 |
| open_todos_klein | 8 | sqlite | 19736 | 19304 – 20286 | 398.57 | 791.91 |
| open_todos_klein | 8 | postgres | 14793 | 13127 – 16264 | 542.58 | 815.90 |
| open_todos_klein | 8 | postgres_keyed | 17499 | 16250 – 17803 | 453.61 | 866.10 |
| open_todos_klein | 8 | pgbench | 20458 | 19033 – 21372 | – | – |
| open_todos_gross | 1 | mesa_socket | 2138 | 2070 – 2211 | 444.67 | 746.01 |
| open_todos_gross | 1 | mesa_inproc | 3164 | 3154 – 3326 | 298.66 | 449.11 |
| open_todos_gross | 1 | sqlite | 2793 | 2727 – 2804 | 346.74 | 486.33 |
| open_todos_gross | 1 | postgres | 1098 | 980 – 1116 | 824.06 | 1573.44 |
| open_todos_gross | 1 | postgres_keyed | 1150 | 1109 – 1170 | 815.90 | 1438.66 |
| open_todos_gross | 1 | pgbench | 1280 | 1257 – 1324 | – | – |
| open_todos_gross | 4 | mesa_socket | 5829 | 5770 – 6387 | 675.36 | 910.28 |
| open_todos_gross | 4 | mesa_inproc | 9659 | 9239 – 10061 | 390.71 | 564.61 |
| open_todos_gross | 4 | sqlite | 6290 | 6201 – 6501 | 599.34 | 1155.81 |
| open_todos_gross | 4 | postgres | 3056 | 2972 – 3153 | 1264.10 | 2058.39 |
| open_todos_gross | 4 | postgres_keyed | 3001 | 2881 – 3108 | 1251.58 | 2206.87 |
| open_todos_gross | 4 | pgbench | 3482 | 3012 – 3484 | – | – |
| open_todos_gross | 8 | mesa_socket | 8649 | 8167 – 9247 | 910.28 | 1453.04 |
| open_todos_gross | 8 | mesa_inproc | 13422 | 12274 – 13691 | 617.51 | 985.70 |
| open_todos_gross | 8 | sqlite | 7754 | 7710 – 8238 | 1046.34 | 1703.81 |
| open_todos_gross | 8 | postgres | 3624 | 2980 – 3782 | 2251.23 | 2858.46 |
| open_todos_gross | 8 | postgres_keyed | 3805 | 2963 – 3992 | 2141.97 | 2692.80 |
| open_todos_gross | 8 | pgbench | 3985 | 3030 – 4113 | – | – |

Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| get_todo | 1 | mesa_inproc | 0.02 |
| get_todo | 1 | sqlite | 0.06 |
| get_todo | 1 | postgres | 1.82 |
| get_todo | 1 | postgres_keyed | 1.95 |
| get_todo | 1 | pgbench | 1.72 |
| get_todo | 4 | mesa_inproc | 0.01 |
| get_todo | 4 | sqlite | 0.05 |
| get_todo | 4 | postgres | 1.84 |
| get_todo | 4 | postgres_keyed | 2.05 |
| get_todo | 4 | pgbench | 1.57 |
| get_todo | 8 | mesa_inproc | 0.03 |
| get_todo | 8 | sqlite | 0.07 |
| get_todo | 8 | postgres | 2.60 |
| get_todo | 8 | postgres_keyed | 2.62 |
| get_todo | 8 | pgbench | 2.35 |
| open_todos_klein | 1 | mesa_inproc | 0.29 |
| open_todos_klein | 1 | sqlite | 0.46 |
| open_todos_klein | 1 | postgres | 1.49 |
| open_todos_klein | 1 | postgres_keyed | 1.32 |
| open_todos_klein | 1 | pgbench | 1.04 |
| open_todos_klein | 4 | mesa_inproc | 0.26 |
| open_todos_klein | 4 | sqlite | 0.55 |
| open_todos_klein | 4 | postgres | 1.45 |
| open_todos_klein | 4 | postgres_keyed | 1.23 |
| open_todos_klein | 4 | pgbench | 1.03 |
| open_todos_klein | 8 | mesa_inproc | 0.32 |
| open_todos_klein | 8 | sqlite | 1.39 |
| open_todos_klein | 8 | postgres | 1.85 |
| open_todos_klein | 8 | postgres_keyed | 1.57 |
| open_todos_klein | 8 | pgbench | 1.34 |
| open_todos_gross | 1 | mesa_inproc | 0.68 |
| open_todos_gross | 1 | sqlite | 0.77 |
| open_todos_gross | 1 | postgres | 1.95 |
| open_todos_gross | 1 | postgres_keyed | 1.86 |
| open_todos_gross | 1 | pgbench | 1.67 |
| open_todos_gross | 4 | mesa_inproc | 0.60 |
| open_todos_gross | 4 | sqlite | 0.93 |
| open_todos_gross | 4 | postgres | 1.91 |
| open_todos_gross | 4 | postgres_keyed | 1.94 |
| open_todos_gross | 4 | pgbench | 1.67 |
| open_todos_gross | 8 | mesa_inproc | 0.64 |
| open_todos_gross | 8 | sqlite | 1.12 |
| open_todos_gross | 8 | postgres | 2.39 |
| open_todos_gross | 8 | postgres_keyed | 2.27 |
| open_todos_gross | 8 | pgbench | 2.17 |

