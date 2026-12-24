N10 (Summary, written by PatioCNC)
N20 (Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
N30 (Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X45 Y20.)
N40 (Tools:                  T1 6 mm flat end mill. No tool change.)
N50 (Cutting:                Down to Z -1 mm. 33 mm of cutting, about 5 s in all.)
N60 (End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
N70 (File 2 of 2: 6 mm flat end mill operation 2)
N80 (Before you start: change to 6 mm flat end mill and touch off Z0 again.)
N90 (PatioCNC - Mach3 / LinuxCNC)
N100 (Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface)
N110 G21 G90 G17 G94
N120 G40 G49 G80
N130 G54
N140 G0 Z5
N150 T1 M6 (Tool 1: 6 mm flat end mill)
N160 M3 S18000
N170 G4 P2
N180 (Operation 2: inside, tool 6 mm)
N190 G0 X45 Y20
N200 G0 Z5
N210 G0 Z0.5
N220 G1 Z0 F800
N230 (Pass 1)
N240 G1 Z-1
N250 G1 F3000
N260 G3 X45 Y30 I0 J5
N270 G3 X45 Y20 I0 J-5
N280 G0 Z5
N290 M5
N300 G0 X0 Y0
N310 M30