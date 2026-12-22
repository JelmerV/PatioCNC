N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 6 mm flat end mill. No tool change.
N80 ; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
N90 ; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
N100 ; when you are ready; the spindle starts again by itself.
N110 ; Cutting:                Down to Z -1 mm. 33 mm of cutting, about 3 s in all.
N120 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N130 ; File 2 of 2: 6 mm flat end mill operation 2
N140 ; Before you start: change to 6 mm flat end mill and touch off Z0 again.
N150 ; PatioCNC - Marlin (no spindle control)
N160 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N170 G21 G90
N180 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N190 ; Spindle: by hand. The program stops to ask you to start and stop it
N200 G0 Z5
N210 ; Tool: 6 mm flat end mill
N220 M0 Start the spindle at 18000 rpm, then resume
N230 ; Operation 2: inside, tool 6 mm
N240 G0 X44.511 Y20.025
N250 G0 Z0.5
N260 G1 Z0 F800
N270 ; Pass 1
N280 G1 Z-1
N290 G1 F3000
N300 G2 X45.489 Y29.975 I0.489 J4.975
N310 G2 X44.511 Y20.025 I-0.489 J-4.975
N320 G0 Z5
N330 M0 Stop the spindle, then resume
N340 G0 X0 Y0
N350 ; End of program