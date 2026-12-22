N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 6 mm flat end mill. No tool change.
N80 ; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
N90 ; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
N100 ; when you are ready; the spindle starts again by itself.
N110 ; Cutting:                Down to Z -1 mm. 33 mm of cutting, about 3 s in all.
N120 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N130 ; File 2 of 2: 6 mm flat end mill operation 2
N140 ; Before you start: change to 6 mm flat end mill and touch off Z0 again.
N150 ; PatioCNC - Marlin (no spindle control)
N160 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N170 G21 G90
N180 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N190 ; Spindle: by hand. The program stops to ask you to start and stop it
N200 ; start code: dust shoe down
N210 M8
N220 G4 P1
N230 G0 Z5
N240 ; Tool: 6 mm flat end mill
N250 M0 Start the spindle at 18000 rpm, then resume
N260 ; Operation 2: inside, tool 6 mm
N270 G0 X44.511 Y20.025
N280 G0 Z0.5
N290 G1 Z0 F800
N300 ; Pass 1
N310 G1 Z-1
N320 G1 F3000
N330 G1 X44.022 Y20.097
N340 G1 X43.528 Y20.222
N350 G1 X43.079 Y20.384
N360 G1 X42.617 Y20.604
N370 G1 X42.174 Y20.875
N380 G1 X41.804 Y21.156
N390 G1 X41.437 Y21.492
N400 G1 X41.095 Y21.877
N410 G1 X40.803 Y22.282
N420 G1 X40.553 Y22.714
N430 G1 X40.384 Y23.079
N440 G1 X40.222 Y23.528
N450 G1 X40.097 Y24.022
N460 G1 X40.025 Y24.511
N470 G1 X40 Y25
N480 G1 X40.025 Y25.489
N490 G1 X40.097 Y25.978
N500 G1 X40.222 Y26.472
N510 G1 X40.384 Y26.921
N520 G1 X40.604 Y27.383
N530 G1 X40.875 Y27.826
N540 G1 X41.156 Y28.196
N550 G1 X41.492 Y28.563
N560 G1 X41.877 Y28.905
N570 G1 X42.282 Y29.197
N580 G1 X42.714 Y29.447
N590 G1 X43.079 Y29.616
N600 G1 X43.528 Y29.778
N610 G1 X44.022 Y29.903
N620 G1 X44.511 Y29.975
N630 G1 X45 Y30
N640 G1 X45.489 Y29.975
N650 G1 X45.978 Y29.903
N660 G1 X46.472 Y29.778
N670 G1 X46.921 Y29.616
N680 G1 X47.383 Y29.396
N690 G1 X47.826 Y29.125
N700 G1 X48.196 Y28.844
N710 G1 X48.563 Y28.508
N720 G1 X48.905 Y28.123
N730 G1 X49.197 Y27.718
N740 G1 X49.447 Y27.286
N750 G1 X49.616 Y26.921
N760 G1 X49.778 Y26.472
N770 G1 X49.903 Y25.978
N780 G1 X49.975 Y25.489
N790 G1 X50 Y25
N800 G1 X49.975 Y24.511
N810 G1 X49.903 Y24.022
N820 G1 X49.778 Y23.528
N830 G1 X49.616 Y23.079
N840 G1 X49.396 Y22.617
N850 G1 X49.125 Y22.174
N860 G1 X48.844 Y21.804
N870 G1 X48.508 Y21.437
N880 G1 X48.123 Y21.095
N890 G1 X47.718 Y20.803
N900 G1 X47.286 Y20.553
N910 G1 X46.921 Y20.384
N920 G1 X46.472 Y20.222
N930 G1 X45.978 Y20.097
N940 G1 X45.489 Y20.025
N950 G1 X45 Y20
N960 G1 X44.511 Y20.025
N970 G0 Z5
N980 M0 Stop the spindle, then resume
N990 G0 X0 Y0
N1000 M9
N1010 ; end code: dust shoe up
N1020 ; End of program