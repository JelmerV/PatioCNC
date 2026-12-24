(Summary, written by PatioCNC)
(Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
(Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X10 Y10.)
(Tools:                  T1 3 mm flat end mill. No tool change.)
(Cutting:                Down to Z -3 mm. 154 mm of cutting, about 10 s in all.)
(End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
(PatioCNC - Mach3 / LinuxCNC)
(Stock 60 x 40 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94
G40 G49 G80
G54
G0 Z5
T1 M6 (Tool 1: 3 mm flat end mill)
M3 S18000
G4 P2
(Operation 1: online, tool 3 mm)
G0 X10 Y10
G0 Z5
G0 Z0.5
G1 Z0 F500
(Pass 1)
G1 Z-1
G1 F1600
G1 X40
G1 Y30
(Pass 2)
G1 Z-2 F500
G1 F1600
G1 Y10
G1 X10
(Pass 3)
G1 Z-3 F500
G1 F1600
G1 X40
G1 Y30
G0 Z5
M5
G0 X0 Y0
M30