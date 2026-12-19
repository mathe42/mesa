### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median und Spannweite über 3 Läufe, in µs.

| Fall | System | Median | Spannweite |
| --- | --- | ---: | ---: |
| get_todo | mesa_socket | 5.00 | 4.99 – 6.50 |
| get_todo | mesa_inproc | 0.72 | 0.62 – 0.77 |
| get_todo | sqlite | 4.04 | 3.83 – 4.04 |
| get_todo | postgres | 119.69 | 113.87 – 130.79 |
| open_todos_klein | mesa_socket | 21.50 | 20.82 – 29.15 |
| open_todos_klein | mesa_inproc | 13.95 | 13.90 – 14.92 |
| open_todos_klein | sqlite | 40.37 | 37.39 – 40.64 |
| open_todos_klein | postgres | 173.18 | 168.17 – 186.47 |
| open_todos_gross | mesa_socket | 148.43 | 142.75 – 229.22 |
| open_todos_gross | mesa_inproc | 78.61 | 78.40 – 102.71 |
| open_todos_gross | sqlite | 161.38 | 160.68 – 195.58 |
| open_todos_gross | postgres | 415.20 | 402.93 – 492.77 |

Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):

| Fall | System | Verhältnis |
| --- | --- | ---: |
| get_todo | mesa_inproc | 0.14 |
| get_todo | sqlite | 0.81 |
| get_todo | postgres | 23.92 |
| open_todos_klein | mesa_inproc | 0.65 |
| open_todos_klein | sqlite | 1.88 |
| open_todos_klein | postgres | 8.05 |
| open_todos_gross | mesa_inproc | 0.53 |
| open_todos_gross | sqlite | 1.09 |
| open_todos_gross | postgres | 2.80 |

### Durchsatz und Perzentile (bench-load, pgbench)

Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. pgbench meldet keine Perzentile. CPU: µs CPU-Zeit je Aufruf (Client- und Serverprozess), Median über die Läufe.

| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 | CPU |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 183063 | 145712 – 184561 | 5.10 | 13.26 | 10.91 |
| get_todo | 1 | mesa_inproc | 1404555 | 1127251 – 1441846 | 0.59 | 1.36 | 0.71 |
| get_todo | 1 | sqlite | 253528 | 238879 – 254534 | 3.75 | 6.41 | 3.94 |
| get_todo | 1 | postgres | 8358 | 8256 – 8439 | 110.42 | 217.22 | 123.59 |
| get_todo | 1 | postgres_keyed | 8150 | 7710 – 8236 | 116.05 | 215.07 | 127.12 |
| get_todo | 1 | pgbench | 9324 | 7884 – 9373 | – | – | – |
| get_todo | 1 | mesa_shm | 1063246 | 842745 – 1080429 | 0.79 | 1.72 | 1.88 |
| get_todo | 4 | mesa_socket | 569840 | 344908 – 593699 | 6.54 | 21.59 | 13.96 |
| get_todo | 4 | mesa_inproc | 4240773 | 3235179 – 4775710 | 0.81 | 1.67 | 0.94 |
| get_todo | 4 | sqlite | 869283 | 838151 – 889549 | 2.32 | 76.41 | 3.50 |
| get_todo | 4 | postgres | 24197 | 21523 – 24243 | 162.77 | 226.04 | 170.93 |
| get_todo | 4 | postgres_keyed | 22753 | 22715 – 22889 | 172.78 | 244.77 | 181.46 |
| get_todo | 4 | pgbench | 29342 | 15735 – 29714 | – | – | – |
| get_todo | 4 | mesa_shm | 3165195 | 2786078 – 3246193 | 1.11 | 1.83 | 2.52 |
| get_todo | 8 | mesa_socket | 521766 | 296073 – 534666 | 7.37 | 129.47 | 22.09 |
| get_todo | 8 | mesa_inproc | 5030109 | 4337754 – 6846797 | 1.12 | 2.13 | 1.59 |
| get_todo | 8 | sqlite | 1811646 | 1683495 – 1841808 | 3.50 | 32.47 | 4.10 |
| get_todo | 8 | postgres | 54142 | 53073 – 56387 | 143.02 | 350.21 | 145.28 |
| get_todo | 8 | postgres_keyed | 51284 | 47802 – 51395 | 154.87 | 326.64 | 154.47 |
| get_todo | 8 | pgbench | 60052 | 36487 – 60538 | – | – | – |
| get_todo | 8 | mesa_shm | 2056991 | 1747195 – 2315781 | 1.34 | 128.19 | 5.30 |
| open_todos_klein | 1 | mesa_socket | 44394 | 36313 – 48548 | 20.14 | 53.94 | 44.67 |
| open_todos_klein | 1 | mesa_inproc | 67940 | 64212 – 72563 | 13.94 | 29.99 | 14.72 |
| open_todos_klein | 1 | sqlite | 26220 | 26111 – 26395 | 36.23 | 72.70 | 38.10 |
| open_todos_klein | 1 | postgres | 5839 | 5553 – 5895 | 159.56 | 295.71 | 175.37 |
| open_todos_klein | 1 | postgres_keyed | 5527 | 5452 – 5742 | 167.70 | 320.21 | 185.26 |
| open_todos_klein | 1 | pgbench | 7504 | 6048 – 7513 | – | – | – |
| open_todos_klein | 1 | mesa_shm | 64726 | 60535 – 65673 | 14.22 | 33.79 | 30.81 |
| open_todos_klein | 4 | mesa_socket | 124468 | 96083 – 124805 | 29.40 | 97.02 | 63.13 |
| open_todos_klein | 4 | mesa_inproc | 208750 | 120563 – 248003 | 16.02 | 41.23 | 19.17 |
| open_todos_klein | 4 | sqlite | 33813 | 32235 – 34330 | 109.33 | 307.71 | 96.20 |
| open_todos_klein | 4 | postgres | 16537 | 15819 – 16857 | 235.22 | 360.82 | 246.77 |
| open_todos_klein | 4 | postgres_keyed | 16310 | 15092 – 16342 | 239.94 | 350.21 | 250.03 |
| open_todos_klein | 4 | pgbench | 20784 | 15476 – 22613 | – | – | – |
| open_todos_klein | 4 | mesa_shm | 172773 | 156692 – 185309 | 21.17 | 56.13 | 45.60 |
| open_todos_klein | 8 | mesa_socket | 128976 | 47642 – 129631 | 34.13 | 196.64 | 89.57 |
| open_todos_klein | 8 | mesa_inproc | 361158 | 136383 – 373650 | 23.62 | 45.09 | 22.14 |
| open_todos_klein | 8 | sqlite | 22290 | 19502 – 23050 | 336.54 | 791.91 | 251.76 |
| open_todos_klein | 8 | postgres | 30503 | 29782 – 30717 | 262.42 | 526.62 | 262.49 |
| open_todos_klein | 8 | postgres_keyed | 29717 | 29667 – 29806 | 273.08 | 486.33 | 269.60 |
| open_todos_klein | 8 | pgbench | 36678 | 23369 – 37301 | – | – | – |
| open_todos_klein | 8 | mesa_shm | 172329 | 57420 – 173093 | 24.58 | 185.25 | 67.14 |
| open_todos_gross | 1 | mesa_socket | 6773 | 4681 – 6971 | 128.19 | 287.01 | 241.84 |
| open_todos_gross | 1 | mesa_inproc | 12439 | 11140 – 12768 | 77.17 | 134.73 | 80.31 |
| open_todos_gross | 1 | sqlite | 5900 | 5878 – 6085 | 161.16 | 275.81 | 169.50 |
| open_todos_gross | 1 | postgres | 2426 | 2405 – 2438 | 383.01 | 776.31 | 529.27 |
| open_todos_gross | 1 | postgres_keyed | 2375 | 2259 – 2405 | 390.71 | 761.01 | 539.02 |
| open_todos_gross | 1 | pgbench | 2584 | 2070 – 2687 | – | – | – |
| open_todos_gross | 1 | mesa_shm | 9268 | 4391 – 9595 | 81.11 | 275.81 | 192.06 |
| open_todos_gross | 4 | mesa_socket | 16207 | 15500 – 17247 | 230.58 | 398.57 | 343.25 |
| open_todos_gross | 4 | mesa_inproc | 39089 | 38151 – 39269 | 90.49 | 159.56 | 102.33 |
| open_todos_gross | 4 | sqlite | 16705 | 16692 – 16958 | 210.83 | 481.51 | 224.42 |
| open_todos_gross | 4 | postgres | 6552 | 6021 – 6770 | 599.34 | 919.38 | 789.68 |
| open_todos_gross | 4 | postgres_keyed | 6417 | 6135 – 6511 | 611.39 | 947.24 | 803.74 |
| open_todos_gross | 4 | pgbench | 7303 | 4688 – 7342 | – | – | – |
| open_todos_gross | 4 | mesa_shm | 16796 | 9581 – 18134 | 230.58 | 435.91 | 338.29 |
| open_todos_gross | 8 | mesa_socket | 24547 | 24540 – 26366 | 301.65 | 761.01 | 368.53 |
| open_todos_gross | 8 | mesa_inproc | 60175 | 58055 – 60377 | 145.90 | 194.70 | 132.94 |
| open_todos_gross | 8 | sqlite | 14608 | 13481 – 15180 | 537.21 | 1088.83 | 434.12 |
| open_todos_gross | 8 | postgres | 9800 | 9196 – 9947 | 799.83 | 1368.83 | 932.97 |
| open_todos_gross | 8 | postgres_keyed | 9612 | 8870 – 9725 | 815.90 | 1368.83 | 951.36 |
| open_todos_gross | 8 | pgbench | 10449 | 7458 – 11126 | – | – | – |
| open_todos_gross | 8 | mesa_shm | 27687 | 11076 – 27955 | 275.81 | 537.21 | 337.30 |

Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| get_todo | 1 | mesa_inproc | 0.13 |
| get_todo | 1 | sqlite | 0.72 |
| get_todo | 1 | postgres | 21.90 |
| get_todo | 1 | postgres_keyed | 22.46 |
| get_todo | 1 | pgbench | 19.63 |
| get_todo | 1 | mesa_shm | 0.17 |
| get_todo | 4 | mesa_inproc | 0.13 |
| get_todo | 4 | sqlite | 0.66 |
| get_todo | 4 | postgres | 23.55 |
| get_todo | 4 | postgres_keyed | 25.04 |
| get_todo | 4 | pgbench | 19.42 |
| get_todo | 4 | mesa_shm | 0.18 |
| get_todo | 8 | mesa_inproc | 0.10 |
| get_todo | 8 | sqlite | 0.29 |
| get_todo | 8 | postgres | 9.64 |
| get_todo | 8 | postgres_keyed | 10.17 |
| get_todo | 8 | pgbench | 8.69 |
| get_todo | 8 | mesa_shm | 0.25 |
| open_todos_klein | 1 | mesa_inproc | 0.65 |
| open_todos_klein | 1 | sqlite | 1.69 |
| open_todos_klein | 1 | postgres | 7.60 |
| open_todos_klein | 1 | postgres_keyed | 8.03 |
| open_todos_klein | 1 | pgbench | 5.92 |
| open_todos_klein | 1 | mesa_shm | 0.69 |
| open_todos_klein | 4 | mesa_inproc | 0.60 |
| open_todos_klein | 4 | sqlite | 3.68 |
| open_todos_klein | 4 | postgres | 7.53 |
| open_todos_klein | 4 | postgres_keyed | 7.63 |
| open_todos_klein | 4 | pgbench | 5.99 |
| open_todos_klein | 4 | mesa_shm | 0.72 |
| open_todos_klein | 8 | mesa_inproc | 0.36 |
| open_todos_klein | 8 | sqlite | 5.79 |
| open_todos_klein | 8 | postgres | 4.23 |
| open_todos_klein | 8 | postgres_keyed | 4.34 |
| open_todos_klein | 8 | pgbench | 3.52 |
| open_todos_klein | 8 | mesa_shm | 0.75 |
| open_todos_gross | 1 | mesa_inproc | 0.54 |
| open_todos_gross | 1 | sqlite | 1.15 |
| open_todos_gross | 1 | postgres | 2.79 |
| open_todos_gross | 1 | postgres_keyed | 2.85 |
| open_todos_gross | 1 | pgbench | 2.62 |
| open_todos_gross | 1 | mesa_shm | 0.73 |
| open_todos_gross | 4 | mesa_inproc | 0.41 |
| open_todos_gross | 4 | sqlite | 0.97 |
| open_todos_gross | 4 | postgres | 2.47 |
| open_todos_gross | 4 | postgres_keyed | 2.53 |
| open_todos_gross | 4 | pgbench | 2.22 |
| open_todos_gross | 4 | mesa_shm | 0.96 |
| open_todos_gross | 8 | mesa_inproc | 0.41 |
| open_todos_gross | 8 | sqlite | 1.68 |
| open_todos_gross | 8 | postgres | 2.50 |
| open_todos_gross | 8 | postgres_keyed | 2.55 |
| open_todos_gross | 8 | pgbench | 2.35 |
| open_todos_gross | 8 | mesa_shm | 0.89 |

### Schreiben (bench-load --write)

Transaktionen/s mit synchronem Commit: Median und Spannweite über die Läufe; p50 und p99 in µs, CPU in µs je Transaktion, Transaktionen je Commit (nur im Prozess): Median über die Läufe. `_g1`: Mesa mit `--group-max 1`, jede Transaktion ein eigener Commit wie vor O7.

| Fall | Clients | System | Transaktionen/s | Spannweite | p50 | p99 | CPU | je Commit |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| add_todo | 1 | mesa_socket | 489 | 482 – 496 | 1919.90 | 3453.33 | 382.91 | – |
| add_todo | 1 | mesa_inproc | 432 | 422 – 441 | 1958.48 | 8372.22 | 258.62 | 1.00 |
| add_todo | 1 | postgres | 811 | 684 – 880 | 1015.57 | 5793.62 | 61.64 | – |
| add_todo | 1 | mesa_inproc_g1 | 401 | 361 – 420 | 1958.48 | 12589.75 | 279.02 | 1.00 |
| add_todo | 1 | mesa_socket_g1 | 462 | 436 – 477 | 1958.48 | 3930.22 | 419.46 | – |
| add_todo | 8 | mesa_socket | 1681 | 1628 – 1727 | 4472.95 | 8045.54 | 268.12 | – |
| add_todo | 8 | mesa_inproc | 1981 | 1772 – 1989 | 3593.55 | 12219.49 | 117.61 | 6.21 |
| add_todo | 8 | postgres | 3259 | 2948 – 3552 | 1919.90 | 17658.09 | 78.53 | – |
| add_todo | 8 | mesa_inproc_g1 | 410 | 408 – 419 | 15827.37 | 74738.27 | 243.25 | 1.00 |
| add_todo | 8 | mesa_socket_g1 | 429 | 405 – 499 | 15670.66 | 112387.85 | 374.15 | – |
| add_todo | 32 | mesa_socket | 5033 | 4300 – 5330 | 6593.68 | 11397.34 | 243.69 | – |
| add_todo | 32 | mesa_inproc | 4513 | 4440 – 4555 | 6793.47 | 14616.31 | 89.98 | 30.35 |
| add_todo | 32 | postgres | 12629 | 10928 – 13371 | 2251.23 | 7655.06 | 66.68 | – |
| add_todo | 32 | mesa_inproc_g1 | 407 | 404 – 413 | 63738.38 | 239410.81 | 250.30 | 1.00 |
| add_todo | 32 | mesa_socket_g1 | 446 | 347 – 504 | 63107.31 | 370923.38 | 376.50 | – |
| set_done | 1 | mesa_socket | 492 | 478 – 497 | 1958.48 | 3351.77 | 396.22 | – |
| set_done | 1 | mesa_inproc | 408 | 378 – 420 | 1958.48 | 16145.50 | 274.99 | 1.00 |
| set_done | 1 | postgres | 980 | 923 – 1029 | 956.71 | 1589.17 | 61.74 | – |
| set_done | 1 | mesa_inproc_g1 | 399 | 243 – 421 | 1939.09 | 16306.95 | 280.02 | 1.00 |
| set_done | 1 | mesa_socket_g1 | 435 | 308 – 484 | 1958.48 | 7140.01 | 421.08 | – |
| set_done | 8 | mesa_socket | 1751 | 1711 – 1756 | 4472.95 | 7140.01 | 276.33 | – |
| set_done | 8 | mesa_inproc | 1642 | 1602 – 1660 | 3930.22 | 29041.06 | 125.24 | 6.27 |
| set_done | 8 | postgres | 3867 | 3818 – 4321 | 1844.98 | 4472.95 | 73.58 | – |
| set_done | 8 | mesa_inproc_g1 | 407 | 381 – 415 | 16969.08 | 78550.67 | 257.80 | 1.00 |
| set_done | 8 | mesa_socket_g1 | 411 | 336 – 494 | 15670.66 | 125387.57 | 398.06 | – |
| set_done | 32 | mesa_socket | 4995 | 4718 – 5046 | 7069.32 | 11284.49 | 252.49 | – |
| set_done | 32 | mesa_inproc | 4152 | 4103 – 4361 | 6999.32 | 27907.89 | 101.30 | 30.39 |
| set_done | 32 | postgres | 14690 | 13853 – 14880 | 2120.76 | 3814.63 | 61.11 | – |
| set_done | 32 | mesa_inproc_g1 | 392 | 380 – 463 | 61863.85 | 277948.52 | 261.09 | 1.00 |
| set_done | 32 | mesa_socket_g1 | 411 | 328 – 419 | 63738.38 | 352920.87 | 468.94 | – |
| rename_todo | 1 | mesa_socket | 480 | 454 – 497 | 1939.09 | 5851.56 | 394.36 | – |
| rename_todo | 1 | mesa_inproc | 345 | 224 – 386 | 1978.07 | 21761.69 | 257.90 | 1.00 |
| rename_todo | 1 | postgres | 1026 | 967 – 1051 | 937.86 | 1410.31 | 59.99 | – |
| rename_todo | 1 | mesa_inproc_g1 | 391 | 388 – 421 | 1919.90 | 15985.64 | 254.34 | 1.00 |
| rename_todo | 1 | mesa_socket_g1 | 398 | 326 – 410 | 2078.97 | 12842.80 | 399.90 | – |
| rename_todo | 8 | mesa_socket | 1665 | 1655 – 1713 | 4472.95 | 8799.29 | 272.49 | – |
| rename_todo | 8 | mesa_inproc | 1775 | 1327 – 1857 | 3351.77 | 26030.19 | 117.33 | 6.20 |
| rename_todo | 8 | postgres | 3816 | 3573 – 4306 | 1844.98 | 7887.01 | 73.61 | – |
| rename_todo | 8 | mesa_inproc_g1 | 404 | 386 – 406 | 15361.89 | 97773.27 | 233.53 | 1.00 |
| rename_todo | 8 | mesa_socket_g1 | 348 | 347 – 394 | 16969.08 | 115793.31 | 443.17 | – |
| rename_todo | 32 | mesa_socket | 3884 | 3868 – 4154 | 8799.29 | 13364.27 | 251.36 | – |
| rename_todo | 32 | mesa_inproc | 4500 | 3200 – 4722 | 6273.66 | 27907.89 | 92.18 | 30.37 |
| rename_todo | 32 | postgres | 14187 | 13501 – 14666 | 2120.76 | 4213.72 | 61.15 | – |
| rename_todo | 32 | mesa_inproc_g1 | 385 | 376 – 419 | 62482.49 | 329175.67 | 244.60 | 1.00 |
| rename_todo | 32 | mesa_socket_g1 | 400 | 381 – 418 | 69709.73 | 227791.18 | 401.46 | – |
| delete_todo | 1 | mesa_socket | 436 | 417 – 448 | 2017.83 | 12341.68 | 393.68 | – |
| delete_todo | 1 | mesa_inproc | 382 | 310 – 415 | 1978.07 | 25014.51 | 279.52 | 1.00 |
| delete_todo | 1 | postgres | 1022 | 892 – 1037 | 937.86 | 1527.16 | 64.59 | – |
| delete_todo | 1 | mesa_inproc_g1 | 431 | 392 – 453 | 1900.89 | 15209.79 | 262.64 | 1.00 |
| delete_todo | 1 | mesa_socket_g1 | 420 | 371 – 427 | 2058.39 | 11062.14 | 397.34 | – |
| delete_todo | 8 | mesa_socket | 1503 | 1454 – 1609 | 4701.12 | 17483.26 | 273.58 | – |
| delete_todo | 8 | mesa_inproc | 1853 | 1563 – 1882 | 3004.27 | 27087.12 | 111.03 | 6.35 |
| delete_todo | 8 | postgres | 4130 | 3735 – 4403 | 1826.71 | 3220.99 | 72.56 | – |
| delete_todo | 8 | mesa_inproc_g1 | 450 | 333 – 454 | 15515.51 | 59449.94 | 243.85 | 1.00 |
| delete_todo | 8 | mesa_socket_g1 | 432 | 367 – 438 | 16145.50 | 55450.03 | 391.62 | – |
| delete_todo | 32 | mesa_socket | 4011 | 3838 – 4072 | 9065.92 | 12971.23 | 250.04 | – |
| delete_todo | 32 | mesa_inproc | 4525 | 4062 – 4616 | 6336.40 | 27631.58 | 96.49 | 30.47 |
| delete_todo | 32 | postgres | 13399 | 13334 – 14018 | 2017.83 | 3253.20 | 56.57 | – |
| delete_todo | 32 | mesa_inproc_g1 | 375 | 372 – 445 | 64375.77 | 206216.38 | 304.47 | 1.00 |
| delete_todo | 32 | mesa_socket_g1 | 435 | 416 – 441 | 65669.72 | 202153.10 | 389.64 | – |

Schreibhypothese: Durchsatz von Mesa geteilt durch den von PostgreSQL (`synchronous_commit = on`), Schwelle 0.80:

| Fall | Clients | System | Verhältnis | ≥ 0.80 |
| --- | ---: | --- | ---: | --- |
| add_todo | 1 | mesa_socket | 0.60 | **nein** |
| add_todo | 1 | mesa_inproc | 0.53 | **nein** |
| add_todo | 1 | mesa_inproc_g1 | 0.49 | **nein** |
| add_todo | 1 | mesa_socket_g1 | 0.57 | **nein** |
| add_todo | 8 | mesa_socket | 0.52 | **nein** |
| add_todo | 8 | mesa_inproc | 0.61 | **nein** |
| add_todo | 8 | mesa_inproc_g1 | 0.13 | **nein** |
| add_todo | 8 | mesa_socket_g1 | 0.13 | **nein** |
| add_todo | 32 | mesa_socket | 0.40 | **nein** |
| add_todo | 32 | mesa_inproc | 0.36 | **nein** |
| add_todo | 32 | mesa_inproc_g1 | 0.03 | **nein** |
| add_todo | 32 | mesa_socket_g1 | 0.04 | **nein** |
| set_done | 1 | mesa_socket | 0.50 | **nein** |
| set_done | 1 | mesa_inproc | 0.42 | **nein** |
| set_done | 1 | mesa_inproc_g1 | 0.41 | **nein** |
| set_done | 1 | mesa_socket_g1 | 0.44 | **nein** |
| set_done | 8 | mesa_socket | 0.45 | **nein** |
| set_done | 8 | mesa_inproc | 0.42 | **nein** |
| set_done | 8 | mesa_inproc_g1 | 0.11 | **nein** |
| set_done | 8 | mesa_socket_g1 | 0.11 | **nein** |
| set_done | 32 | mesa_socket | 0.34 | **nein** |
| set_done | 32 | mesa_inproc | 0.28 | **nein** |
| set_done | 32 | mesa_inproc_g1 | 0.03 | **nein** |
| set_done | 32 | mesa_socket_g1 | 0.03 | **nein** |
| rename_todo | 1 | mesa_socket | 0.47 | **nein** |
| rename_todo | 1 | mesa_inproc | 0.34 | **nein** |
| rename_todo | 1 | mesa_inproc_g1 | 0.38 | **nein** |
| rename_todo | 1 | mesa_socket_g1 | 0.39 | **nein** |
| rename_todo | 8 | mesa_socket | 0.44 | **nein** |
| rename_todo | 8 | mesa_inproc | 0.47 | **nein** |
| rename_todo | 8 | mesa_inproc_g1 | 0.11 | **nein** |
| rename_todo | 8 | mesa_socket_g1 | 0.09 | **nein** |
| rename_todo | 32 | mesa_socket | 0.27 | **nein** |
| rename_todo | 32 | mesa_inproc | 0.32 | **nein** |
| rename_todo | 32 | mesa_inproc_g1 | 0.03 | **nein** |
| rename_todo | 32 | mesa_socket_g1 | 0.03 | **nein** |
| delete_todo | 1 | mesa_socket | 0.43 | **nein** |
| delete_todo | 1 | mesa_inproc | 0.37 | **nein** |
| delete_todo | 1 | mesa_inproc_g1 | 0.42 | **nein** |
| delete_todo | 1 | mesa_socket_g1 | 0.41 | **nein** |
| delete_todo | 8 | mesa_socket | 0.36 | **nein** |
| delete_todo | 8 | mesa_inproc | 0.45 | **nein** |
| delete_todo | 8 | mesa_inproc_g1 | 0.11 | **nein** |
| delete_todo | 8 | mesa_socket_g1 | 0.10 | **nein** |
| delete_todo | 32 | mesa_socket | 0.30 | **nein** |
| delete_todo | 32 | mesa_inproc | 0.34 | **nein** |
| delete_todo | 32 | mesa_inproc_g1 | 0.03 | **nein** |
| delete_todo | 32 | mesa_socket_g1 | 0.03 | **nein** |

Gruppencommit: Durchsatz mit Standardgrenze geteilt durch den mit `--group-max 1`:

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| add_todo | 1 | mesa_socket | 1.06 |
| add_todo | 1 | mesa_inproc | 1.08 |
| add_todo | 8 | mesa_socket | 3.92 |
| add_todo | 8 | mesa_inproc | 4.83 |
| add_todo | 32 | mesa_socket | 11.28 |
| add_todo | 32 | mesa_inproc | 11.09 |
| set_done | 1 | mesa_socket | 1.13 |
| set_done | 1 | mesa_inproc | 1.02 |
| set_done | 8 | mesa_socket | 4.26 |
| set_done | 8 | mesa_inproc | 4.03 |
| set_done | 32 | mesa_socket | 12.15 |
| set_done | 32 | mesa_inproc | 10.59 |
| rename_todo | 1 | mesa_socket | 1.21 |
| rename_todo | 1 | mesa_inproc | 0.88 |
| rename_todo | 8 | mesa_socket | 4.78 |
| rename_todo | 8 | mesa_inproc | 4.39 |
| rename_todo | 32 | mesa_socket | 9.71 |
| rename_todo | 32 | mesa_inproc | 11.69 |
| delete_todo | 1 | mesa_socket | 1.04 |
| delete_todo | 1 | mesa_inproc | 0.89 |
| delete_todo | 8 | mesa_socket | 3.48 |
| delete_todo | 8 | mesa_inproc | 4.12 |
| delete_todo | 32 | mesa_socket | 9.22 |
| delete_todo | 32 | mesa_inproc | 12.07 |

