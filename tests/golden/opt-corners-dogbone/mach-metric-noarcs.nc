(Summary, written by PatioCNC)
(Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
(Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X13 Y18.)
(Tools:                  T1 6 mm flat end mill. No tool change.)
(Cutting:                Down to Z -4 mm. 715 mm of cutting, about 24 s in all.)
(End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
(PatioCNC - Mach3 / LinuxCNC)
(Stock 110 x 60 x 10 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94
G40 G49 G80
G54
G0 Z5
T1 M6 (Tool 1: 6 mm flat end mill)
M3 S18000
G4 P2
(Operation 1: pocket, tool 6 mm)
G0 X13 Y18
G0 Z0.5
G1 Z0 F800
(Pass 1)
G1 Z-2
G1 F3000
G1 Y32
G1 X12.121 Y32.879
G1 X13 Y32
G1 X47
G1 X47.879 Y32.879
G1 X47 Y32
G1 Y18
G1 X47.879 Y17.121
G1 X47 Y18
G1 X13
G1 X12.121 Y17.121
G1 X13 Y18
G1 X15.4 Y20.4
G1 X15.4
G1 Y29.6
G1 X44.6
G1 Y20.4
G1 X15.4
G1 X17.8 Y22.8
G1 Y27.2
G1 X42.2
G1 Y22.8
G1 X17.8
G0 Z5
G0 X13 Y18
G0 Z-1.5
G1 Z-2 F800
(Pass 2)
G1 Z-4
G1 F3000
G1 Y32
G1 X12.121 Y32.879
G1 X13 Y32
G1 X47
G1 X47.879 Y32.879
G1 X47 Y32
G1 Y18
G1 X47.879 Y17.121
G1 X47 Y18
G1 X13
G1 X12.121 Y17.121
G1 X13 Y18
G1 X15.4 Y20.4
G1 X15.4
G1 Y29.6
G1 X44.6
G1 Y20.4
G1 X15.4
G1 X17.8 Y22.8
G1 Y27.2
G1 X42.2
G1 Y22.8
G1 X17.8
G0 Z5
(Operation 2: inside, tool 6 mm)
G0 X63 Y18
G0 Z0.5
G1 Z0 F800
(Pass 1)
G1 Z-2
G1 F3000
G1 Y37
G1 X62.121 Y37.879
G1 X63 Y37
G1 X83.834
G1 X84.066 Y37.402
G1 X83.834 Y37
G1 X94.804 Y18
G1 X97.402 Y16.5
G1 X94.804 Y18
G1 X63
G1 X62.121 Y17.121
G1 X63 Y18
(Pass 2)
G1 Z-4 F800
G1 F3000
G1 Y37
G1 X62.121 Y37.879
G1 X63 Y37
G1 X83.834
G1 X84.066 Y37.402
G1 X83.834 Y37
G1 X94.804 Y18
G1 X97.402 Y16.5
G1 X94.804 Y18
G1 X63
G1 X62.121 Y17.121
G1 X63 Y18
G0 Z5
M5
G0 X0 Y0
M30