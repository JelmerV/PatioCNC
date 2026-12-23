N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 3 mm flat end mill, T2 6 mm flat end mill. No tool change.
N80 ; Pauses:                 The program stops 4 times with the spindle off: 'Start the spindle at
N90 ; 18000 rpm, then resume', 'Stop the spindle and change tool to 6 mm,
N100 ; then touch off Z 0 and resume', 'Start the spindle at 18000 rpm, then
N110 ; resume', 'Stop the spindle, then resume'. Resume it when you are
N120 ; ready; the spindle starts again by itself.
N130 ; Cutting:                Down to Z -1 mm. 94 mm of cutting, about 6 s in all.
N140 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N150 ; PatioCNC - Marlin (no spindle control)
N160 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N170 G21 G90
N180 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N190 ; Spindle: by hand. The program stops to ask you to start and stop it
N200 G0 Z5
N210 ; Tool: 3 mm flat end mill
N220 M0 Start the spindle at 18000 rpm, then resume
N230 ; Operation 1: outside, tool 3 mm
N240 G0 X20 Y3.5
N250 G0 Z0.5
N260 G1 Z0 F500
N270 ; Pass 1
N280 G1 Z-1
N290 G1 F1600
N300 G3 X21.499 Y4.96 I0 J1.5
N310 G1 X21.5 Y15
N320 G3 X20 Y16.5 I-1.501 J-0.001
N330 G1 X5
N340 G3 X3.501 Y15.04 I0 J-1.5
N350 G1 X3.5 Y5
N360 G3 X5 Y3.5 I1.501 J0.001
N370 G1 X20
N380 G0 Z5
N390 M0 Stop the spindle and change tool to 6 mm, then touch off Z 0 and resume
N400 ; Tool: 6 mm flat end mill
N410 G0 Z5
N420 M0 Start the spindle at 18000 rpm, then resume
N430 ; Operation 2: inside, tool 6 mm
N440 G0 X44.511 Y20.025
N450 G0 Z0.5
N460 G1 Z0 F800
N470 ; Pass 1
N480 G1 Z-1
N490 G1 F3000
N500 G2 X45.489 Y29.975 I0.489 J4.975
N510 G2 X44.511 Y20.025 I-0.489 J-4.975
N520 G0 Z5
N530 M0 Stop the spindle, then resume
N540 G0 X0 Y0
N550 ; End of program