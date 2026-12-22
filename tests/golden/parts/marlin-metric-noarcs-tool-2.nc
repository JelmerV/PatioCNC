; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; Spindle (!):            Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 3 mm flat end mill. No tool change.
; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
; when you are ready; the spindle starts again by itself.
; Cutting:                Down to Z -6 mm. 1647 mm of cutting, about 1 min 58 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; File 2 of 2: 3 mm flat end mill operations 2, 3
; Before you start: change to 3 mm flat end mill and touch off Z0 again.
; PatioCNC - Marlin (no spindle control)
; Stock 300 x 200 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
G0 Z5
; Tool: 3 mm flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 2: pocket, tool 3 mm
G0 X29.5 Y37.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-2
G1 F1600
G1 Y46.5
G1 X51.5
G1 Y37.5
G1 X29.5
G1 X30.7 Y38.7
G1 Y45.3
G1 X50.3
G1 Y38.7
G1 X30.7
G1 X31.9 Y39.9
G1 Y44.1
G1 X49.1
G1 Y39.9
G1 X31.9
G1 X33.1 Y41.1
G1 Y42.9
G1 X47.9
G1 Y41.1
G1 X33.1
G0 Z5
G0 X29.5 Y37.5
G0 Z-1.5
G1 Z-2 F500
; Pass 2
G1 Z-4
G1 F1600
G1 Y46.5
G1 X51.5
G1 Y37.5
G1 X29.5
G1 X30.7 Y38.7
G1 Y45.3
G1 X50.3
G1 Y38.7
G1 X30.7
G1 X31.9 Y39.9
G1 Y44.1
G1 X49.1
G1 Y39.9
G1 X31.9
G1 X33.1 Y41.1
G1 Y42.9
G1 X47.9
G1 Y41.1
G1 X33.1
G0 Z5
G0 X29.5 Y97.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-2
G1 F1600
G1 Y106.5
G1 X51.5
G1 Y97.5
G1 X29.5
G1 X30.7 Y98.7
G1 Y105.3
G1 X50.3
G1 Y98.7
G1 X30.7
G1 X31.9 Y99.9
G1 Y104.1
G1 X49.1
G1 Y99.9
G1 X31.9
G1 X33.1 Y101.1
G1 Y102.9
G1 X47.9
G1 Y101.1
G1 X33.1
G0 Z5
G0 X29.5 Y97.5
G0 Z-1.5
G1 Z-2 F500
; Pass 2
G1 Z-4
G1 F1600
G1 Y106.5
G1 X51.5
G1 Y97.5
G1 X29.5
G1 X30.7 Y98.7
G1 Y105.3
G1 X50.3
G1 Y98.7
G1 X30.7
G1 X31.9 Y99.9
G1 Y104.1
G1 X49.1
G1 Y99.9
G1 X31.9
G1 X33.1 Y101.1
G1 Y102.9
G1 X47.9
G1 Y101.1
G1 X33.1
G0 Z5
G0 X153.5 Y39.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-2
G1 F1600
G1 Y61.5
G1 X162.5
G1 Y39.5
G1 X153.5
G1 X154.7 Y40.7
G1 Y60.3
G1 X161.3
G1 Y40.7
G1 X154.7
G1 X155.9 Y41.9
G1 Y59.1
G1 X160.1
G1 Y41.9
G1 X155.9
G1 X157.1 Y43.1
G1 Y57.9
G1 X158.9
G1 Y43.1
G1 X157.1
G0 Z5
G0 X153.5 Y39.5
G0 Z-1.5
G1 Z-2 F500
; Pass 2
G1 Z-4
G1 F1600
G1 Y61.5
G1 X162.5
G1 Y39.5
G1 X153.5
G1 X154.7 Y40.7
G1 Y60.3
G1 X161.3
G1 Y40.7
G1 X154.7
G1 X155.9 Y41.9
G1 Y59.1
G1 X160.1
G1 Y41.9
G1 X155.9
G1 X157.1 Y43.1
G1 Y57.9
G1 X158.9
G1 Y43.1
G1 X157.1
G0 Z5
G0 X238.5 Y37.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-2
G1 F1600
G1 Y46.5
G1 X260.5
G1 Y37.5
G1 X238.5
G1 X239.7 Y38.7
G1 Y45.3
G1 X259.3
G1 Y38.7
G1 X239.7
G1 X240.9 Y39.9
G1 Y44.1
G1 X258.1
G1 Y39.9
G1 X240.9
G1 X242.1 Y41.1
G1 Y42.9
G1 X256.9
G1 Y41.1
G1 X242.1
G0 Z5
G0 X238.5 Y37.5
G0 Z-1.5
G1 Z-2 F500
; Pass 2
G1 Z-4
G1 F1600
G1 Y46.5
G1 X260.5
G1 Y37.5
G1 X238.5
G1 X239.7 Y38.7
G1 Y45.3
G1 X259.3
G1 Y38.7
G1 X239.7
G1 X240.9 Y39.9
G1 Y44.1
G1 X258.1
G1 Y39.9
G1 X240.9
G1 X242.1 Y41.1
G1 Y42.9
G1 X256.9
G1 Y41.1
G1 X242.1
G0 Z5
; Operation 3: drill, tool 3 mm
G0 X220 Y60
G0 Z1
; Pass 1
G1 Z-1.5 F500
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 Y40
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 X160 Y80
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 X140
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 X70 Y120
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 Y100
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 Y60
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 Y40
; Pass 1
G1 Z-1.5
G0 Z1
G0 Z-1.2
; Pass 2
G1 Z-3
G0 Z1
G0 Z-2.7
; Pass 3
G1 Z-4.5
G0 Z1
G0 Z-4.2
; Pass 4
G1 Z-6
G0 Z1
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
; End of program