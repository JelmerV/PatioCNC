N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 3 mm flat end mill, T2 6 mm flat end mill. The program pauses 1
N80 ; time for you to change the tool -to 6 mm: 6 mm flat end mill-.
N90 ; At a tool change (!):   Touch off Z0 again with the new tool before you resume: the controller
N100 ; does not know how long each tool is.
N110 ; Pauses:                 The program stops 3 times with the spindle off: 'Start the spindle at
N120 ; 18000 rpm, then resume', 'Start the spindle at 18000 rpm, then
N130 ; resume', 'Stop the spindle, then resume'. Resume it when you are
N140 ; ready; the spindle starts again by itself.
N150 ; Cutting:                Down to Z -1 mm. 94 mm of cutting, about 6 s in all.
N160 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N170 ; PatioCNC - Marlin (no spindle control)
N180 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N190 G21 G90
N200 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N210 ; Spindle: by hand. The program stops to ask you to start and stop it
N220 ; start code: dust shoe down
N230 M8
N240 G4 P1
N250 G0 Z5
N260 ; Tool: 3 mm flat end mill
N270 M0 Start the spindle at 18000 rpm, then resume
N280 ; Operation 1: outside, tool 3 mm
N290 G0 X20 Y3.5
N300 G0 Z0.5
N310 G1 Z0 F500
N320 ; Pass 1
N330 G1 Z-1
N340 G1 F1600
N350 G1 X20.328 Y3.536
N360 G1 X20.641 Y3.644
N370 G1 X20.922 Y3.817
N380 G1 X21.158 Y4.047
N390 G1 X21.339 Y4.324
N400 G1 X21.454 Y4.633
N410 G1 X21.499 Y4.96
N420 G1 X21.5 Y15
N430 G1 X21.464 Y15.328
N440 G1 X21.356 Y15.641
N450 G1 X21.183 Y15.922
N460 G1 X20.953 Y16.158
N470 G1 X20.676 Y16.339
N480 G1 X20.367 Y16.454
N490 G1 X20 Y16.5
N500 G1 X5
N510 G1 X4.672 Y16.464
N520 G1 X4.359 Y16.356
N530 G1 X4.078 Y16.183
N540 G1 X3.842 Y15.953
N550 G1 X3.661 Y15.676
N560 G1 X3.546 Y15.367
N570 G1 X3.501 Y15.04
N580 G1 X3.5 Y5
N590 G1 X3.536 Y4.672
N600 G1 X3.644 Y4.359
N610 G1 X3.817 Y4.078
N620 G1 X4.047 Y3.842
N630 G1 X4.324 Y3.661
N640 G1 X4.633 Y3.546
N650 G1 X5 Y3.5
N660 G1 X20
N670 G0 Z5
N680 M0 Stop the spindle and change tool to 6 mm: 6 mm flat end mill, then touch off Z 0 and resume
N690 ; Tool: 6 mm flat end mill
N700 G0 Z5
N710 M0 Start the spindle at 18000 rpm, then resume
N720 ; Operation 2: inside, tool 6 mm
N730 G0 X44.511 Y20.025
N740 G0 Z0.5
N750 G1 Z0 F800
N760 ; Pass 1
N770 G1 Z-1
N780 G1 F3000
N790 G1 X44.022 Y20.097
N800 G1 X43.528 Y20.222
N810 G1 X43.079 Y20.384
N820 G1 X42.617 Y20.604
N830 G1 X42.174 Y20.875
N840 G1 X41.804 Y21.156
N850 G1 X41.437 Y21.492
N860 G1 X41.095 Y21.877
N870 G1 X40.803 Y22.282
N880 G1 X40.553 Y22.714
N890 G1 X40.384 Y23.079
N900 G1 X40.222 Y23.528
N910 G1 X40.097 Y24.022
N920 G1 X40.025 Y24.511
N930 G1 X40 Y25
N940 G1 X40.025 Y25.489
N950 G1 X40.097 Y25.978
N960 G1 X40.222 Y26.472
N970 G1 X40.384 Y26.921
N980 G1 X40.604 Y27.383
N990 G1 X40.875 Y27.826
N1000 G1 X41.156 Y28.196
N1010 G1 X41.492 Y28.563
N1020 G1 X41.877 Y28.905
N1030 G1 X42.282 Y29.197
N1040 G1 X42.714 Y29.447
N1050 G1 X43.079 Y29.616
N1060 G1 X43.528 Y29.778
N1070 G1 X44.022 Y29.903
N1080 G1 X44.511 Y29.975
N1090 G1 X45 Y30
N1100 G1 X45.489 Y29.975
N1110 G1 X45.978 Y29.903
N1120 G1 X46.472 Y29.778
N1130 G1 X46.921 Y29.616
N1140 G1 X47.383 Y29.396
N1150 G1 X47.826 Y29.125
N1160 G1 X48.196 Y28.844
N1170 G1 X48.563 Y28.508
N1180 G1 X48.905 Y28.123
N1190 G1 X49.197 Y27.718
N1200 G1 X49.447 Y27.286
N1210 G1 X49.616 Y26.921
N1220 G1 X49.778 Y26.472
N1230 G1 X49.903 Y25.978
N1240 G1 X49.975 Y25.489
N1250 G1 X50 Y25
N1260 G1 X49.975 Y24.511
N1270 G1 X49.903 Y24.022
N1280 G1 X49.778 Y23.528
N1290 G1 X49.616 Y23.079
N1300 G1 X49.396 Y22.617
N1310 G1 X49.125 Y22.174
N1320 G1 X48.844 Y21.804
N1330 G1 X48.508 Y21.437
N1340 G1 X48.123 Y21.095
N1350 G1 X47.718 Y20.803
N1360 G1 X47.286 Y20.553
N1370 G1 X46.921 Y20.384
N1380 G1 X46.472 Y20.222
N1390 G1 X45.978 Y20.097
N1400 G1 X45.489 Y20.025
N1410 G1 X45 Y20
N1420 G1 X44.511 Y20.025
N1430 G0 Z5
N1440 M0 Stop the spindle, then resume
N1450 G0 X0 Y0
N1460 M9
N1470 ; end code: dust shoe up
N1480 ; End of program