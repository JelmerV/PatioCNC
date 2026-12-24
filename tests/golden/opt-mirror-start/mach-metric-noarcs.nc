(Summary, written by PatioCNC)
(Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
(Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X16 Y8.5.)
(Tools:                  T1 3 mm flat end mill. No tool change.)
(Cutting:                Down to Z -1 mm. 131 mm of cutting, about 9 s in all.)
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
G0 X16 Y8.5
G0 Z5
G0 Z0.5
G1 Z0 F500
(Pass 1)
G1 Z-1
G1 F1600
G1 X10
G1 X9.633 Y8.546
G1 X9.324 Y8.661
G1 X9.047 Y8.842
G1 X8.817 Y9.078
G1 X8.644 Y9.359
G1 X8.536 Y9.672
G1 X8.5 Y10
G1 Y40
G1 X8.546 Y40.367
G1 X8.661 Y40.676
G1 X8.842 Y40.953
G1 X9.078 Y41.183
G1 X9.359 Y41.356
G1 X9.672 Y41.464
G1 X10 Y41.5
G1 X40
G1 X40.367 Y41.454
G1 X40.676 Y41.339
G1 X40.953 Y41.158
G1 X41.183 Y40.922
G1 X41.356 Y40.641
G1 X41.464 Y40.328
G1 X41.5 Y40
G1 X41.499 Y9.96
G1 X41.454 Y9.633
G1 X41.339 Y9.324
G1 X41.158 Y9.047
G1 X40.922 Y8.817
G1 X40.641 Y8.644
G1 X40.328 Y8.536
G1 X40 Y8.5
G1 X16
G0 Z5
M5
G0 X0 Y0
M30