#!/usr/bin/env python3
"""VERIFICA la formula del /proc/loadavg: load1 = (TASK_RUNNING + TASK_UNINTERRUPTIBLE) / nproc."""
import os, time

def estados():
    R=D=S=0
    for d in os.listdir("/proc"):
        if not d.isdigit(): continue
        try:
            with open("/proc/%s/stat"%d) as f:
                txt=f.read()
            i=txt.rfind(")")
            st=txt[i+2]
            if st=="R": R+=1
            elif st=="D": D+=1
            else: S+=1
        except Exception:
            pass
    return R,D,S

print("nproc            :", os.cpu_count())
for _ in range(3):
    la=open("/proc/loadavg").read().split()
    R,D,S=estados()
    print("loadavg         :", la[0], " campo4 (runnable):", la[3])
    print("medido R=%d  D=%d  otros=%d  ->  (R+D)/nproc = %.2f" % (R,D,S,(R+D)/os.cpu_count()))
    print("   D como porcentaje de (R+D): %.1f%%" % (100*D/max(1,R+D)))
    print()
    time.sleep(2)
