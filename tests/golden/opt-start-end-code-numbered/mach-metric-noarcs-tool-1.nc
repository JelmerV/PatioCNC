N10 (Summary, written by PatioCNC)
N20 (Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
N30 (Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X20 Y3.5.)
N40 (Tools:                  T1 3 mm flat end mill. No tool change.)
N50 (Cutting:                Down to Z -1 mm. 61 mm of cutting, about 6 s in all.)
N60 (End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
N70 (File 1 of 2: 3 mm flat end mill operation 1)
N80 (PatioCNC - Mach3 / LinuxCNC)
N90 (Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface)
N100 G21 G90 G17 G94
N110 G40 G49 G80
N120 G54
N130 (start code: dust shoe down)
N140 M8
N150 G4 P1
N160 G0 Z5
N170 T1 M6 (Tool 1: 3 mm flat end mill)
N180 M3 S18000
N190 G4 P2
N200 (Operation 1: outside, tool 3 mm)
N210 G0 X20 Y3.5
N220 G0 Z5
N230 G0 Z0.5
N240 G1 Z0 F500
N250 (Pass 1)
N260 G1 Z-1
N270 G1 F1600
N280 G1 X5
N290 G1 X4.633 Y3.546
N300 G1 X4.324 Y3.661
N310 G1 X4.047 Y3.842
N320 G1 X3.817 Y4.078
N330 G1 X3.644 Y4.359
N340 G1 X3.536 Y4.672
N350 G1 X3.5 Y5
N360 G1 X3.501 Y15.04
N370 G1 X3.546 Y15.367
N380 G1 X3.661 Y15.676
N390 G1 X3.842 Y15.953
N400 G1 X4.078 Y16.183
N410 G1 X4.359 Y16.356
N420 G1 X4.672 Y16.464
N430 G1 X5 Y16.5
N440 G1 X20
N450 G1 X20.367 Y16.454
N460 G1 X20.676 Y16.339
N470 G1 X20.953 Y16.158
N480 G1 X21.183 Y15.922
N490 G1 X21.356 Y15.641
N500 G1 X21.464 Y15.328
N510 G1 X21.5 Y15
N520 G1 X21.499 Y4.96
N530 G1 X21.454 Y4.633
N540 G1 X21.339 Y4.324
N550 G1 X21.158 Y4.047
N560 G1 X20.922 Y3.817
N570 G1 X20.641 Y3.644
N580 G1 X20.328 Y3.536
N590 G1 X20 Y3.5
N600 G0 Z5
N610 M5
N620 G0 X0 Y0
N630 M9
N640 (end code: dust shoe up)
N650 M30