N10 ; Summary, written by PatioCNC
N20 ; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
N30 ; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
N40 ; speed shown, and again before a tool change and at the end to stop it.
N50 ; There is no work coordinate system: jog to the zero of the job and set
N60 ; it with G92 X0 Y0 Z0 first.
N70 ; Tools:                  T1 3 mm flat end mill, T2 6 mm flat end mill. The program pauses 1
N80 ; time for you to change the tool -to 6 mm: 6 mm flat end mill-.
N90 ; At a tool change (!):   Touch off Z0 again with the new tool before you resume: the controller
N100 ; does not know how long each tool is.
N110 ; Pauses:                 The program stops 3 times with the spindle off: 'Start the spindle at
N120 ; 18000 rpm, then resume', 'Start the spindle at 18000 rpm, then
N130 ; resume', 'Stop the spindle, then resume'. Resume it when you are
N140 ; ready; the spindle starts again by itself.
N150 ; Cutting:                Down to Z -1 mm. 94 mm of cutting, about 6 s in all.
N160 ; End:                    Lifts to Z 5 mm, goes to X0 Y0.
N170 ; PatioCNC - Marlin (no spindle control)
N180 ; Stock 60 x 40 x 6 mm; XY0 = lower-left corner of stock, Z0 = top surface
N190 G21 G90
N200 ; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
N210 ; Spindle: by hand. The program stops to ask you to start and stop it
N220 G0 Z5
N230 ; Tool: 3 mm flat end mill
N240 M0 Start the spindle at 18000 rpm, then resume
N250 ; Operation 1: outside, tool 3 mm
N260 G0 X20 Y3.5
N270 G0 Z0.5
N280 G1 Z0 F500
N290 ; Pass 1
N300 G1 Z-1
N310 G1 F1600
N320 G3 X21.499 Y4.96 I0 J1.5
N330 G1 X21.5 Y15
N340 G3 X20 Y16.5 I-1.501 J-0.001
N350 G1 X5
N360 G3 X3.501 Y15.04 I0 J-1.5
N370 G1 X3.5 Y5
N380 G3 X5 Y3.5 I1.501 J0.001
N390 G1 X20
N400 G0 Z5
N410 M0 Stop the spindle and change tool to 6 mm: 6 mm flat end mill, then touch off Z 0 and resume
N420 ; Tool: 6 mm flat end mill
N430 G0 Z5
N440 M0 Start the spindle at 18000 rpm, then resume
N450 ; Operation 2: inside, tool 6 mm
N460 G0 X44.511 Y20.025
N470 G0 Z0.5
N480 G1 Z0 F800
N490 ; Pass 1
N500 G1 Z-1
N510 G1 F3000
N520 G2 X45.489 Y29.975 I0.489 J4.975
N530 G2 X44.511 Y20.025 I-0.489 J-4.975
N540 G0 Z5
N550 M0 Stop the spindle, then resume
N560 G0 X0 Y0
N570 ; End of program