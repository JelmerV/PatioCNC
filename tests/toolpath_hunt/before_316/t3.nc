(Summary, written by PatioCNC)
(Zero:                   XY0 = lower-left corner of stock, Z0 = top surface, in G54)
(Start:                  Starts the spindle at 18000 rpm and waits 2 s, then moves to X18.2)
(                        Y18.2.)
(Tools:                  T1 f6 flat. No tool change.)
(Cutting:                Down to Z -18 mm. 1067 mm of cutting, about 37 s in all.)
(End:                    Lifts to Z 5 mm, stops the spindle, goes to X0 Y0.)
(PatioCNC - GRBL)
(Stock 120 x 70 x 18 mm; XY0 = lower-left corner of stock, Z0 = top surface)
G21 G90 G17 G94 G54
G0 Z5
(Tool: f6 flat)
M3 S18000
G4 P2
(Operation 1: inside, tool 6 mm)
G0 X18.2 Y18.2
G0 Z0.5
G1 Z0 F800
(Pass 1)
G1 Z-3
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
(Pass 2)
G1 Z-6 F800
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
(Pass 3)
G1 Z-9 F800
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
(Pass 4)
G1 Z-12 F800
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
(Pass 5)
G1 Z-15 F800
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
(Pass 6)
G1 Z-18 F800
G1 F3000
G1 Y51.8
G1 X51.8
G1 Y18.2
G1 X18.2
G0 Z5
(Operation 1: finishing pass to size, full depth)
G0 X18 Y18
G0 Z0.5
G1 Z0 F800
(Pass 6)
G1 Z-18
G1 F3000
G1 Y52
G1 X52
G1 Y18
G1 X18
G0 Z5
G0 X73
G0 Z0.5
G1 Z0 F800
(Pass 6)
G1 Z-18
G1 F3000
G1 Y52
G1 X73.35
G1 Y18
G1 X73
G0 Z5
M5
G0 X0 Y0
M2