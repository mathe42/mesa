### Schreiben (bench-load --write)

Transaktionen/s mit synchronem Commit: Median und Spannweite über die Läufe; p50 und p99 in µs, CPU in µs je Transaktion, Transaktionen je Commit (nur im Prozess): Median über die Läufe. `_g1`: Mesa mit `--group-max 1`, jede Transaktion ein eigener Commit wie vor O7.

| Fall | Clients | System | Transaktionen/s | Spannweite | p50 | p99 | CPU | je Commit |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| add_todo | 1 | mesa_socket | 2083 | 1175 – 2316 | 410.64 | 761.01 | 384.54 | – |
| add_todo | 1 | mesa_inproc | 1676 | 1588 – 1910 | 453.61 | 1264.10 | 370.85 | 1.00 |
| add_todo | 1 | mesa_inproc_g1 | 1920 | 1489 – 2052 | 472.02 | 1046.34 | 373.52 | 1.00 |
| add_todo | 1 | mesa_socket_g1 | 1661 | 1483 – 1727 | 537.21 | 1067.37 | 483.40 | – |
| add_todo | 8 | mesa_socket | 4102 | 2136 – 4122 | 1826.71 | 9915.26 | 308.89 | – |
| add_todo | 8 | mesa_inproc | 4077 | 3144 – 4326 | 1738.06 | 5679.46 | 201.54 | 4.78 |
| add_todo | 8 | mesa_inproc_g1 | 1936 | 1732 – 1959 | 3814.63 | 7069.32 | 358.29 | 1.00 |
| add_todo | 8 | mesa_socket_g1 | 1741 | 1390 – 1794 | 4608.49 | 8625.91 | 558.96 | – |
| add_todo | 32 | mesa_socket | 5314 | 4025 – 5583 | 5297.34 | 24766.84 | 276.86 | – |
| add_todo | 32 | mesa_inproc | 4581 | 3165 – 5014 | 6028.86 | 27907.89 | 190.62 | 29.78 |
| add_todo | 32 | mesa_inproc_g1 | 1844 | 1619 – 2224 | 15985.64 | 36509.35 | 363.00 | 1.00 |
| add_todo | 32 | mesa_socket_g1 | 1665 | 1620 – 1782 | 18013.02 | 40732.33 | 538.96 | – |
| set_done | 1 | mesa_socket | 1962 | 1538 – 2177 | 435.91 | 784.07 | 414.15 | – |
| set_done | 1 | mesa_inproc | 1560 | 1043 – 1659 | 486.33 | 2038.01 | 336.19 | 1.00 |
| set_done | 1 | mesa_inproc_g1 | 2046 | 1453 – 2078 | 453.61 | 910.28 | 345.95 | 1.00 |
| set_done | 1 | mesa_socket_g1 | 1715 | 1528 – 1790 | 537.21 | 1088.83 | 519.57 | – |
| set_done | 8 | mesa_socket | 4173 | 3021 – 4193 | 1826.71 | 3253.20 | 311.50 | – |
| set_done | 8 | mesa_inproc | 2584 | 2083 – 4239 | 2486.76 | 9156.58 | 224.28 | 4.57 |
| set_done | 8 | mesa_inproc_g1 | 1710 | 1177 – 2189 | 3930.22 | 14471.59 | 352.75 | 1.00 |
| set_done | 8 | mesa_socket_g1 | 1637 | 1528 – 2108 | 4472.95 | 8712.17 | 553.88 | – |
| set_done | 32 | mesa_socket | 4955 | 4060 – 5820 | 5567.55 | 23800.44 | 270.22 | – |
| set_done | 32 | mesa_inproc | 4329 | 2809 – 5348 | 6659.62 | 17834.68 | 201.79 | 29.43 |
| set_done | 32 | mesa_inproc_g1 | 1796 | 1635 – 2223 | 14762.47 | 39142.97 | 364.70 | 1.00 |
| set_done | 32 | mesa_socket_g1 | 1633 | 1527 – 1812 | 18558.83 | 39929.74 | 588.43 | – |
| rename_todo | 1 | mesa_socket | 1859 | 1824 – 2180 | 423.09 | 1035.98 | 478.73 | – |
| rename_todo | 1 | mesa_inproc | 1740 | 1492 – 2153 | 506.07 | 1110.71 | 382.59 | 1.00 |
| rename_todo | 1 | mesa_inproc_g1 | 1990 | 1662 – 2080 | 444.67 | 824.06 | 359.77 | 1.00 |
| rename_todo | 1 | mesa_socket_g1 | 1846 | 1523 – 2213 | 486.33 | 919.38 | 452.06 | – |
| rename_todo | 8 | mesa_socket | 3933 | 3551 – 4578 | 1653.70 | 5244.89 | 288.35 | – |
| rename_todo | 8 | mesa_inproc | 3887 | 2918 – 4769 | 1958.48 | 5297.34 | 234.32 | 4.68 |
| rename_todo | 8 | mesa_inproc_g1 | 2096 | 1732 – 2255 | 3285.73 | 12341.68 | 331.48 | 1.00 |
| rename_todo | 8 | mesa_socket_g1 | 1892 | 1706 – 2405 | 4009.21 | 6089.15 | 511.89 | – |
| rename_todo | 32 | mesa_socket | 5887 | 5026 – 6434 | 5040.23 | 16306.95 | 255.45 | – |
| rename_todo | 32 | mesa_inproc | 5260 | 3908 – 5681 | 5567.55 | 28468.84 | 190.01 | 29.89 |
| rename_todo | 32 | mesa_inproc_g1 | 1683 | 1480 – 2235 | 18013.02 | 40732.33 | 403.28 | 1.00 |
| rename_todo | 32 | mesa_socket_g1 | 1940 | 1649 – 2228 | 15827.37 | 35789.97 | 483.89 | – |
| delete_todo | 1 | mesa_socket | 2257 | 1594 – 2290 | 418.90 | 695.82 | 378.06 | – |
| delete_todo | 1 | mesa_inproc | 1731 | 1463 – 1947 | 486.33 | 928.58 | 384.49 | 1.00 |
| delete_todo | 1 | mesa_inproc_g1 | 2039 | 1827 – 2257 | 427.32 | 919.38 | 308.06 | 1.00 |
| delete_todo | 1 | mesa_socket_g1 | 1550 | 1383 – 1721 | 511.13 | 1410.31 | 475.75 | – |
| delete_todo | 8 | mesa_socket | 3853 | 3796 – 4723 | 1755.44 | 3702.44 | 310.29 | – |
| delete_todo | 8 | mesa_inproc | 3872 | 3556 – 4355 | 2017.83 | 4255.86 | 225.97 | 5.09 |
| delete_todo | 8 | mesa_inproc_g1 | 1779 | 1717 – 2431 | 3969.52 | 8289.33 | 384.50 | 1.00 |
| delete_todo | 8 | mesa_socket_g1 | 1692 | 1551 – 1975 | 4428.67 | 21546.23 | 540.07 | – |
| delete_todo | 32 | mesa_socket | 5510 | 5201 – 5904 | 5141.54 | 29921.04 | 258.07 | – |
| delete_todo | 32 | mesa_inproc | 5043 | 5017 – 5782 | 5679.46 | 18931.87 | 173.32 | 30.11 |
| delete_todo | 32 | mesa_inproc_g1 | 1744 | 1734 – 2128 | 16801.07 | 42810.09 | 375.99 | 1.00 |
| delete_todo | 32 | mesa_socket_g1 | 1859 | 1593 – 2130 | 15827.37 | 37243.19 | 480.09 | – |

Gruppencommit: Durchsatz mit Standardgrenze geteilt durch den mit `--group-max 1`:

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| add_todo | 1 | mesa_socket | 1.25 |
| add_todo | 1 | mesa_inproc | 0.87 |
| add_todo | 8 | mesa_socket | 2.36 |
| add_todo | 8 | mesa_inproc | 2.11 |
| add_todo | 32 | mesa_socket | 3.19 |
| add_todo | 32 | mesa_inproc | 2.48 |
| set_done | 1 | mesa_socket | 1.14 |
| set_done | 1 | mesa_inproc | 0.76 |
| set_done | 8 | mesa_socket | 2.55 |
| set_done | 8 | mesa_inproc | 1.51 |
| set_done | 32 | mesa_socket | 3.03 |
| set_done | 32 | mesa_inproc | 2.41 |
| rename_todo | 1 | mesa_socket | 1.01 |
| rename_todo | 1 | mesa_inproc | 0.87 |
| rename_todo | 8 | mesa_socket | 2.08 |
| rename_todo | 8 | mesa_inproc | 1.85 |
| rename_todo | 32 | mesa_socket | 3.03 |
| rename_todo | 32 | mesa_inproc | 3.13 |
| delete_todo | 1 | mesa_socket | 1.46 |
| delete_todo | 1 | mesa_inproc | 0.85 |
| delete_todo | 8 | mesa_socket | 2.28 |
| delete_todo | 8 | mesa_inproc | 2.18 |
| delete_todo | 32 | mesa_socket | 2.96 |
| delete_todo | 32 | mesa_inproc | 2.89 |

