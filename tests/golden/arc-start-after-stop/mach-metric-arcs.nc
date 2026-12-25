(Summary, written by PatioCNC)
(Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
(Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X30.015)
(                        Y10.5.)
(Tools:                  T1 3 mm flat end mill. No tool change.)
(Pauses:                 The program stops 1 time with the spindle off: 'move X10 Y2 away'.)
(                        Resume it when you are ready; the spindle starts again by itself.)
(Cutting:                Down to Z -1 mm. 122 mm of cutting, about 12 s in all.)
(End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
(PatioCNC - Mach3 / LinuxCNC)
(Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94
G40 G49 G80
G54
G0 Z5
T1 M6 (Tool 1: 3 mm flat end mill)
M3 S18000
G4 P2
(Operation 1: outside, tool 3 mm)
G0 X30.015 Y10.5
G0 Z5
G0 Z0.5
G1 Z0 F500
(Pass 1)
G1 Z-1
G1 F1600
G2 X29.985 Y29.5 I-0.015 J9.5
G2 X30.015 Y10.5 I0.015 J-9.5
G0 Z5
M5
M0 (move X10 Y2 away)
G0 Z5
M3 S18000
G4 P2
(Operation 2: outside, tool 3 mm)
G0 X30.015 Y10.5
G0 Z0.5
G1 Z0 F500
(Pass 1)
G1 Z-1
G1 F1600
G2 X29.985 Y29.5 I-0.015 J9.5
G2 X30.015 Y10.5 I0.015 J-9.5
G0 Z5
M5
G0 X0 Y0
M30