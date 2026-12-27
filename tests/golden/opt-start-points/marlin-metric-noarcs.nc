; Summary, written by PatioCNC
; Zero:                   XY0 = lower-left corner of stock, Z0 = top surface
; SPINDLE:                Not run by the program: it stops -M0- to ask you to start it at the
; speed shown, and again before a tool change and at the end to stop it.
; There is no work coordinate system: jog to the zero of the job and set
; it with G92 X0 Y0 Z0 first.
; Tools:                  T1 3 mm flat end mill. No tool change.
; Pauses:                 The program stops 2 times with the spindle off: 'Start the spindle at
; 18000 rpm, then resume', 'Stop the spindle, then resume'. Resume it
; when you are ready; the spindle starts again by itself.
; Cutting:                Down to Z -2 mm. 520 mm of cutting, about 28 s in all.
; End:                    Lifts to Z 5 mm, goes to X0 Y0.
; PatioCNC - Marlin (no spindle control)
; Stock 100 x 60 x 12 mm; XY0 = lower-left corner of stock, Z0 = top surface
G21 G90
; Marlin: jog the tool to the zero of the job and set it there with G92 X0 Y0 Z0 before you run this file
; Spindle: by hand. The program stops to ask you to start and stop it
G0 Z5
; Tool: 3 mm flat end mill
M0 Start the spindle at 18000 rpm, then resume
; Operation 1: outside, tool 3 mm
G0 X41.499 Y16
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-1
G1 F1600
G1 Y9.96
G1 X41.454 Y9.633
G1 X41.339 Y9.324
G1 X41.158 Y9.047
G1 X40.922 Y8.817
G1 X40.641 Y8.644
G1 X40.328 Y8.536
G1 X40 Y8.5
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
G1 X41.499 Y16
; Pass 2
G1 Z-2 F500
G1 F1600
G1 Y9.96
G1 X41.454 Y9.633
G1 X41.339 Y9.324
G1 X41.158 Y9.047
G1 X40.922 Y8.817
G1 X40.641 Y8.644
G1 X40.328 Y8.536
G1 X40 Y8.5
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
G1 X41.499 Y16
G0 Z5
; Operation 2: inside, tool 3 mm
G0 X69 Y43.5
G0 Z0.5
G1 Z0 F500
; Pass 1
G1 Z-1
G1 F1600
G1 X88.5
G1 Y11.5
G1 X56.5
G1 Y43.5
G1 X69
; Pass 2
G1 Z-2 F500
G1 F1600
G1 X88.5
G1 Y11.5
G1 X56.5
G1 Y43.5
G1 X69
G0 Z5
M0 Stop the spindle, then resume
G0 X0 Y0
; End of program