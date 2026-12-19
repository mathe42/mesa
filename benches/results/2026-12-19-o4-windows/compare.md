Hinweis: Lauf 3 der neuen Seite (b) wurde während bench-load (mesa_shm) abgebrochen, weil der Rechner zu wenig Speicher hatte; die Rohdaten von b/run3 sind unvollständig. Der Vergleich unten nimmt deshalb die Läufe 1 und 2 beider Seiten (bench-compare über eine Kopie ohne run3).

### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median über 2 (alt) und 2 (neu) Läufe, in µs. Neu / alt < 1: schneller.

| Fall | System (neu) | alt | neu | neu / alt |
| --- | --- | ---: | ---: | ---: |
| get_todo | mesa_socket | 8.65 | 9.18 | 1.06 |
| get_todo | mesa_shm | 8.65 | 1.75 | 0.20 |
| get_todo | mesa_inproc | 1.69 | 1.44 | 0.85 |
| get_todo | sqlite | 28.40 | 28.83 | 1.02 |
| open_todos_klein | mesa_socket | 43.31 | 44.77 | 1.03 |
| open_todos_klein | mesa_shm | 43.31 | 31.25 | 0.72 |
| open_todos_klein | mesa_inproc | 23.67 | 30.39 | 1.28 |
| open_todos_klein | sqlite | 117.78 | 141.29 | 1.20 |
| open_todos_gross | mesa_socket | 247.80 | 255.19 | 1.03 |
| open_todos_gross | mesa_shm | 247.80 | 236.19 | 0.95 |
| open_todos_gross | mesa_inproc | 109.96 | 138.19 | 1.26 |
| open_todos_gross | sqlite | 257.68 | 339.34 | 1.32 |

### Durchsatz, Perzentile und CPU-Zeit (bench-load)

Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt).

| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 125428 | 113383 | 0.90 | 7.79 | 8.56 | 15.19 | 19.05 | 15.97 | 17.54 |
| get_todo | 1 | mesa_socket_nospin | 22681 | 21654 | 0.95 | 42.48 | 46.33 | 76.95 | 75.61 | 47.05 | 45.16 |
| get_todo | 1 | mesa_shm | 125428 | 537058 | 4.28 | 7.79 | 1.66 | 15.19 | 2.67 | 15.97 | 3.71 |
| get_todo | 1 | mesa_shm_nospin | 22681 | 20513 | 0.90 | 42.48 | 46.70 | 76.95 | 76.80 | 47.05 | 58.15 |
| get_todo | 1 | mesa_shm_200 | 125428 | 565638 | 4.51 | 7.79 | 1.61 | 15.19 | 2.42 | 15.97 | 3.51 |
| get_todo | 1 | mesa_inproc | 705280 | 751236 | 1.07 | 1.26 | 1.21 | 2.20 | 2.05 | 1.42 | 1.32 |
| get_todo | 1 | sqlite | 33056 | 33219 | 1.00 | 29.99 | 29.69 | 46.46 | 46.46 | 30.02 | 29.95 |
| get_todo | 4 | mesa_socket | 414632 | 412712 | 1.00 | 9.36 | 9.41 | 19.20 | 19.91 | 19.13 | 19.24 |
| get_todo | 4 | mesa_socket_nospin | 72096 | 91302 | 1.27 | 58.02 | 43.77 | 118.65 | 60.01 | 64.05 | 45.70 |
| get_todo | 4 | mesa_shm | 414632 | 2290320 | 5.52 | 9.36 | 1.61 | 19.20 | 2.25 | 19.13 | 3.48 |
| get_todo | 4 | mesa_shm_nospin | 72096 | 87037 | 1.21 | 58.02 | 46.70 | 118.65 | 63.26 | 64.05 | 57.20 |
| get_todo | 4 | mesa_shm_200 | 414632 | 2153510 | 5.19 | 9.36 | 1.66 | 19.20 | 2.52 | 19.13 | 3.65 |
| get_todo | 4 | mesa_inproc | 2601388 | 2722954 | 1.05 | 1.46 | 1.41 | 2.15 | 2.05 | 1.54 | 1.46 |
| get_todo | 4 | sqlite | 117906 | 117656 | 1.00 | 32.15 | 32.31 | 67.16 | 66.47 | 32.92 | 32.95 |
| get_todo | 8 | mesa_socket | 501164 | 479715 | 0.96 | 10.00 | 11.02 | 92.28 | 90.66 | 22.50 | 24.39 |
| get_todo | 8 | mesa_socket_nospin | 160690 | 186341 | 1.16 | 50.73 | 42.91 | 82.61 | 64.84 | 52.40 | 43.35 |
| get_todo | 8 | mesa_shm | 501164 | 3137622 | 6.26 | 10.00 | 1.61 | 92.28 | 2.21 | 22.50 | 3.75 |
| get_todo | 8 | mesa_shm_nospin | 160690 | 201842 | 1.26 | 50.73 | 39.85 | 82.61 | 72.41 | 52.40 | 47.47 |
| get_todo | 8 | mesa_shm_200 | 501164 | 3078862 | 6.14 | 10.00 | 1.61 | 92.28 | 2.25 | 22.50 | 3.79 |
| get_todo | 8 | mesa_inproc | 4832038 | 5176382 | 1.07 | 1.56 | 1.50 | 2.21 | 2.00 | 1.65 | 1.54 |
| get_todo | 8 | sqlite | 222021 | 256304 | 1.15 | 29.43 | 25.89 | 150.00 | 116.70 | 31.79 | 27.96 |
| open_todos_klein | 1 | mesa_socket | 23776 | 23248 | 0.98 | 44.43 | 44.43 | 62.03 | 62.02 | 83.81 | 85.52 |
| open_todos_klein | 1 | mesa_socket_nospin | 14386 | 13534 | 0.94 | 67.81 | 69.87 | 108.89 | 121.38 | 71.60 | 76.71 |
| open_todos_klein | 1 | mesa_shm | 23776 | 34176 | 1.44 | 44.43 | 30.29 | 62.03 | 44.21 | 83.81 | 58.37 |
| open_todos_klein | 1 | mesa_shm_nospin | 14386 | 13426 | 0.93 | 67.81 | 73.06 | 108.89 | 114.34 | 71.60 | 88.16 |
| open_todos_klein | 1 | mesa_shm_200 | 23776 | 33152 | 1.39 | 44.43 | 30.74 | 62.03 | 45.32 | 83.81 | 59.91 |
| open_todos_klein | 1 | mesa_inproc | 41628 | 41828 | 1.00 | 23.15 | 23.15 | 37.92 | 38.28 | 23.95 | 23.81 |
| open_todos_klein | 1 | sqlite | 7700 | 8201 | 1.07 | 121.97 | 117.21 | 199.59 | 185.28 | 129.86 | 121.78 |
| open_todos_klein | 4 | mesa_socket | 84096 | 88876 | 1.06 | 45.80 | 44.66 | 101.03 | 75.50 | 93.54 | 88.57 |
| open_todos_klein | 4 | mesa_socket_nospin | 45774 | 53055 | 1.16 | 84.53 | 75.28 | 156.64 | 97.03 | 93.19 | 78.49 |
| open_todos_klein | 4 | mesa_shm | 84096 | 123978 | 1.47 | 45.80 | 31.68 | 101.03 | 48.14 | 93.54 | 63.80 |
| open_todos_klein | 4 | mesa_shm_nospin | 45774 | 48942 | 1.07 | 84.53 | 80.71 | 156.64 | 118.98 | 93.19 | 93.25 |
| open_todos_klein | 4 | mesa_shm_200 | 84096 | 123777 | 1.47 | 45.80 | 32.31 | 101.03 | 46.93 | 93.54 | 64.16 |
| open_todos_klein | 4 | mesa_inproc | 126064 | 133554 | 1.06 | 34.47 | 33.96 | 48.87 | 45.32 | 31.51 | 29.81 |
| open_todos_klein | 4 | sqlite | 20641 | 20468 | 0.99 | 190.87 | 188.06 | 312.38 | 356.71 | 191.51 | 190.07 |
| open_todos_klein | 8 | mesa_socket | 99872 | 123362 | 1.24 | 54.17 | 45.32 | 795.46 | 541.70 | 114.16 | 92.97 |
| open_todos_klein | 8 | mesa_socket_nospin | 78772 | 101164 | 1.28 | 106.06 | 79.12 | 212.11 | 107.17 | 108.39 | 80.15 |
| open_todos_klein | 8 | mesa_shm | 99872 | 166037 | 1.66 | 54.17 | 34.13 | 795.46 | 263.55 | 114.16 | 70.31 |
| open_todos_klein | 8 | mesa_shm_nospin | 78772 | 97860 | 1.24 | 106.06 | 81.92 | 212.11 | 116.26 | 108.39 | 89.78 |
| open_todos_klein | 8 | mesa_shm_200 | 99872 | 167068 | 1.67 | 54.17 | 33.46 | 795.46 | 284.23 | 114.16 | 70.62 |
| open_todos_klein | 8 | mesa_inproc | 227772 | 230596 | 1.01 | 36.43 | 35.52 | 53.38 | 57.90 | 35.05 | 33.78 |
| open_todos_klein | 8 | sqlite | 20915 | 21236 | 1.02 | 362.65 | 357.26 | 800.18 | 791.91 | 374.46 | 371.36 |
| open_todos_gross | 1 | mesa_socket | 3940 | 3931 | 1.00 | 241.17 | 247.32 | 452.00 | 357.69 | 364.51 | 365.31 |
| open_todos_gross | 1 | mesa_socket_nospin | 4974 | 4926 | 0.99 | 196.64 | 196.64 | 290.11 | 302.02 | 204.19 | 206.69 |
| open_todos_gross | 1 | mesa_shm | 3940 | 4412 | 1.12 | 241.17 | 223.80 | 452.00 | 300.45 | 364.51 | 340.89 |
| open_todos_gross | 1 | mesa_shm_nospin | 4974 | 4941 | 0.99 | 196.64 | 199.61 | 290.11 | 282.76 | 204.19 | 215.05 |
| open_todos_gross | 1 | mesa_shm_200 | 3940 | 5008 | 1.27 | 241.17 | 197.62 | 452.00 | 261.15 | 364.51 | 334.88 |
| open_todos_gross | 1 | mesa_inproc | 7153 | 7076 | 0.99 | 133.41 | 134.73 | 231.74 | 231.81 | 139.46 | 140.84 |
| open_todos_gross | 1 | sqlite | 2858 | 2960 | 1.04 | 333.23 | 328.27 | 552.60 | 521.64 | 350.15 | 335.62 |
| open_todos_gross | 4 | mesa_socket | 12892 | 13520 | 1.05 | 291.62 | 287.02 | 563.39 | 456.01 | 420.22 | 403.76 |
| open_todos_gross | 4 | mesa_socket_nospin | 13946 | 15340 | 1.10 | 279.06 | 259.83 | 510.37 | 390.79 | 287.86 | 260.82 |
| open_todos_gross | 4 | mesa_shm | 12892 | 15670 | 1.22 | 291.62 | 253.44 | 563.39 | 388.77 | 420.22 | 361.77 |
| open_todos_gross | 4 | mesa_shm_nospin | 13946 | 15396 | 1.10 | 279.06 | 259.83 | 510.37 | 381.15 | 287.86 | 270.88 |
| open_todos_gross | 4 | mesa_shm_200 | 12892 | 17346 | 1.35 | 291.62 | 227.17 | 563.39 | 360.83 | 420.22 | 367.51 |
| open_todos_gross | 4 | mesa_inproc | 19716 | 20190 | 1.02 | 219.39 | 217.22 | 248.45 | 250.94 | 202.14 | 197.35 |
| open_todos_gross | 4 | sqlite | 8306 | 8836 | 1.06 | 513.74 | 498.58 | 847.78 | 623.68 | 478.71 | 448.23 |
| open_todos_gross | 8 | mesa_socket | 18820 | 20988 | 1.12 | 416.46 | 328.60 | 1229.95 | 937.63 | 525.24 | 439.38 |
| open_todos_gross | 8 | mesa_socket_nospin | 25681 | 27596 | 1.07 | 294.53 | 278.57 | 583.13 | 511.24 | 301.82 | 284.05 |
| open_todos_gross | 8 | mesa_shm | 18820 | 27528 | 1.46 | 416.46 | 278.57 | 1229.95 | 498.63 | 525.24 | 385.20 |
| open_todos_gross | 8 | mesa_shm_nospin | 25681 | 28249 | 1.10 | 294.53 | 275.81 | 583.13 | 481.51 | 301.82 | 288.39 |
| open_todos_gross | 8 | mesa_shm_200 | 18820 | 27383 | 1.46 | 416.46 | 259.83 | 1229.95 | 602.94 | 525.24 | 386.38 |
| open_todos_gross | 8 | mesa_inproc | 35505 | 36782 | 1.04 | 229.44 | 224.92 | 326.48 | 279.99 | 223.97 | 215.61 |
| open_todos_gross | 8 | sqlite | 10389 | 14933 | 1.44 | 792.37 | 534.55 | 3086.05 | 804.07 | 757.84 | 531.87 |

### Schreiben (bench-stages, ADR 0020)

Median über die Läufe, µs je Transaktion mit synchronem Commit, im selben Prozess. Durchsatz neu / alt = alt / neu; die Schreibhypothese der Etappe verlangt mindestens 0,80.

| Reihe | alt | neu | Durchsatz neu / alt | |
| --- | ---: | ---: | ---: | --- |
| schreiben_add_todo | 507.1 | 495.5 | 1.02 | erfüllt |
| schreiben_delete_todo | 495.7 | 394.6 | 1.26 | erfüllt |
| schreiben_rename_todo | 634.1 | 409.5 | 1.55 | erfüllt |
| schreiben_set_done | 499.3 | 440.9 | 1.13 | erfüllt |

### Abnahme von O4 (ADR 0022)

- get_todo, 1 Client: p50 neu / alt = 0.21 (≤ 0.35: **erfüllt**), Durchsatz = 4.28 (≥ 2.5: **erfüllt**), CPU je Aufruf = 0.23 (≤ 0.5: **erfüllt**)
- open_todos_klein, 1 Client: p50 neu / alt = 0.68 (≤ 0.85: **erfüllt**)
- open_todos_gross, 1 Client: p50 neu / alt = 0.93 (≤ 0.95: **erfüllt**)
- get_todo, 4 Clients: Durchsatz neu / alt = 5.52, p99 neu / alt = 0.12 (≥ 1 und ≤ 2): **erfüllt**
- get_todo, 8 Clients: Durchsatz neu / alt = 6.26, p99 neu / alt = 0.02 (≥ 1 und ≤ 2): **erfüllt**
- open_todos_klein, 4 Clients: Durchsatz neu / alt = 1.47, p99 neu / alt = 0.48 (≥ 1 und ≤ 2): **erfüllt**
- open_todos_klein, 8 Clients: Durchsatz neu / alt = 1.66, p99 neu / alt = 0.33 (≥ 1 und ≤ 2): **erfüllt**
- open_todos_gross, 4 Clients: Durchsatz neu / alt = 1.22, p99 neu / alt = 0.69 (≥ 1 und ≤ 2): **erfüllt**
- open_todos_gross, 8 Clients: Durchsatz neu / alt = 1.46, p99 neu / alt = 0.41 (≥ 1 und ≤ 2): **erfüllt**
- mesa_socket, get_todo, 1 Clients: Durchsatz neu / alt = 0.90 (≥ 0.95): **verfehlt**
- mesa_socket: jeder Fall mit Durchsatz neu / alt ≥ 0.95, sofern oben nicht anders genannt
- mesa_socket_nospin, open_todos_klein, 1 Clients: Durchsatz neu / alt = 0.94 (≥ 0.95): **verfehlt**
- mesa_socket_nospin: jeder Fall mit Durchsatz neu / alt ≥ 0.95, sofern oben nicht anders genannt
- Vergleichsgröße SQLite, get_todo, 1 Client: Durchsatz neu / alt = 1.00 (Drift der Sitzung)

