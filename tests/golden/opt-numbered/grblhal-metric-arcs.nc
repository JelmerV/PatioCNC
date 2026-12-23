N10 (Summary, written by PatioCNC)
N20 (Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
N30 (Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X20 Y3.5.)
N40 (Tools:                  T1 3 mm flat end mill, T2 6 mm flat end mill. The program pauses 1)
N50 (                        time for you to change the tool -to 6 mm: 6 mm flat end mill-.)
N60 (At a tool change (!):   Touch off Z0 again with the new tool before you resume: the controller)
N70 (                        does not know how long each tool is.)
N80 (Cutting:                Down to Z -1 mm. 94 mm of cutting, about 10 s in all.)
N90 (End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
N100 (PatioCNC - grblHAL)
N110 (Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface)
N120 G21 G90 G17 G94 G54
N130 G0 Z5
N140 (Tool: 3 mm flat end mill)
N150 M3 S18000
N160 G4 P2
N170 (Operation 1: outside, tool 3 mm)
N180 G0 X20 Y3.5
N190 G0 Z0.5
N200 G1 Z0 F500
N210 (Pass 1)
N220 G1 Z-1
N230 G1 F1600
N240 G3 X21.499 Y4.96 I0 J1.5
N250 G1 X21.5 Y15
N260 G3 X20 Y16.5 I-1.501 J-0.001
N270 G1 X5
N280 G3 X3.501 Y15.04 I0 J-1.5
N290 G1 X3.5 Y5
N300 G3 X5 Y3.5 I1.501 J0.001
N310 G1 X20
N320 G0 Z5
N330 M5
N340 M0 ; Change tool to 6 mm: 6 mm flat end mill, then touch off Z0 and resume
N350 (Tool: 6 mm flat end mill)
N360 G0 Z5
N370 M3 S18000
N380 G4 P2
N390 (Operation 2: inside, tool 6 mm)
N400 G0 X44.511 Y20.025
N410 G0 Z0.5
N420 G1 Z0 F800
N430 (Pass 1)
N440 G1 Z-1
N450 G1 F3000
N460 G2 X45.489 Y29.975 I0.489 J4.975
N470 G2 X44.511 Y20.025 I-0.489 J-4.975
N480 G0 Z5
N490 M5
N500 G0 X0 Y0
N510 M2