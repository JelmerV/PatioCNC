N10 (Summary, written by PatioCNC)
N20 (Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
N30 (Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X20 Y3.5.)
N40 (Tools:                  T1 3 mm flat end mill, T2 6 mm flat end mill. 1 tool change -M6-.)
N50 (Cutting:                Down to Z -1 mm. 94 mm of cutting, about 10 s in all.)
N60 (End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
N70 (PatioCNC - Mach3 / LinuxCNC)
N80 (Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface)
N90 G21 G90 G17 G94
N100 G40 G49 G80
N110 G54
N120 G0 Z5
N130 T1 M6 (Tool 1: 3 mm flat end mill)
N140 M3 S18000
N150 G4 P2
N160 (Operation 1: outside, tool 3 mm)
N170 G0 X20 Y3.5
N180 G0 Z0.5
N190 G1 Z0 F500
N200 (Pass 1)
N210 G1 Z-1
N220 G1 F1600
N230 G3 X21.499 Y4.96 I0 J1.5
N240 G1 X21.5 Y15
N250 G3 X20 Y16.5 I-1.501 J-0.001
N260 G1 X5
N270 G3 X3.501 Y15.04 I0 J-1.5
N280 G1 X3.5 Y5
N290 G3 X5 Y3.5 I1.501 J0.001
N300 G1 X20
N310 G0 Z5
N320 M5
N330 T2 M6 (Tool 2: 6 mm flat end mill)
N340 M3 S18000
N350 G4 P2
N360 (Operation 2: inside, tool 6 mm)
N370 G0 X44.511 Y20.025
N380 G0 Z0.5
N390 G1 Z0 F800
N400 (Pass 1)
N410 G1 Z-1
N420 G1 F3000
N430 G2 X45.489 Y29.975 I0.489 J4.975
N440 G2 X44.511 Y20.025 I-0.489 J-4.975
N450 G0 Z5
N460 M5
N470 G0 X0 Y0
N480 M30