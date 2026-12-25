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
N130 G0 Z5
N140 T1 M6 (Tool 1: 3 mm flat end mill)
N150 M3 S18000
N160 G4 P2
N170 (Operation 1: outside, tool 3 mm)
N180 G0 X20 Y3.5
N190 G0 Z5
N200 G0 Z0.5
N210 G1 Z0 F500
N220 (Pass 1)
N230 G1 Z-1
N240 G1 F1600
N250 G1 X5
N260 G2 X3.5 Y5 I0 J1.5
N270 G1 X3.501 Y15.04
N280 G2 X5 Y16.5 I1.499 J-0.04
N290 G1 X20
N300 G2 X21.5 Y15 I0 J-1.5
N310 G1 X21.499 Y4.96
N320 G2 X20 Y3.5 I-1.499 J0.04
N330 G0 Z5
N340 M5
N350 G0 X0 Y0
N360 M30