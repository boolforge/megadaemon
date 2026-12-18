#!/usr/bin/env python3
"""bbva_triage.py - the triage of a banking APK: what does it check for root?

Two passes:
  1. FAST (no decompiler): the strings of the DEX and of the native libraries.
     The indicators of a rooted phone are literal strings (the paths of su, the
     names of the modules, the properties of the boot) and they live in the
     string pool of the DEX even when the code is obfuscated.
  2. DEEP (jadx): the classes that use those strings, the native library that
     does the attestation, and the calls that decide.

Usage: bbva_triage.py <apk> [out-dir]
"""
import json
import os
import re
import sys
import zipfile

INDICATORS = [
    ("su binary", ["/system/bin/su", "/system/xbin/su", "/sbin/su", "/su",
                   "/system/sd/xbin/su", "/su/bin/su", "/debug_ramdisk/su",
                   "/data/adb/ksu/bin/su", "/data/adb/magisk", "/data/adb/modules"]),
    ("magisk", ["magisk", "Magisk", "MAGISK", "com.topjohnwu.magisk", "shamiko",
                "Shamiko", "zygisk", "Zygisk", "denylist", "DenyList"]),
    ("kernel su", ["kernelsu", "KernelSU", "ksud", "kernelSU", "me.weishu.kernelsu",
                   "com.rifsxd.ksunext", "SukiSU", "APatch", "apatch", "kernelsu_next"]),
    ("superuser", ["supersu", "SuperSU", "eu.chainfire.supersu", "com.noshufou.android.su",
                   "com.thirdparty.superuser", "topjohnwu", "busybox", "BusyBox"]),
    ("build props", ["ro.debuggable", "ro.build.tags", "ro.secure", "test-keys",
                     "ro.boot.flash.locked", "ro.boot.verifiedbootstate", "orange.state",
                     "ro.build.type", "ro.product.device", "ro.build.fingerprint"]),
    ("mounts", ["/proc/mounts", "/proc/self/mounts", "magisk_patches", "tmpfs /sbin",
                "/dev/.magisk", "overlay", "worker", "/proc/self/mountinfo"]),
    ("process", ["/proc/self/attr", "/proc/self/status", "TracerPid", "ro.kernel.qemu",
                 "/proc/version", "/proc/sys/kernel/random/boot_id"]),
    ("attestation", ["playintegrity", "PlayIntegrity", "safetynet", "SafetyNet",
                     "attest", "Attest", "deviceIntegrity", "MEETS_DEVICE_INTEGRITY",
                     "MEETS_BASIC_INTEGRITY", "appIntegrity", "AppIntegrity",
                     "IntegrityManager", "IntegrityTokenRequest", "safetynet_attestation"]),
    ("selinux", ["u:r:su:s0", "u:r:magisk:s0", "permissive", "getenforce"]),
    ("packages", ["com.topjohnwu.magisk", "com.knoxplatform", "de.robv.android.xposed",
                  "org.lsposed", "com.rifsxd.ksunext", "io.github.huskydg.magisk"]),
]


def triage_strings(blob, name, findings):
    hits = {}
    for label, needles in INDICATORS:
        found = [n for n in needles if n.encode() in blob]
        if found:
            hits[label] = found
    if hits:
        findings.setdefault(name, {}).update(hits)
    return hits


def main():
    apk = sys.argv[1]
    out = sys.argv[2] if len(sys.argv) > 2 else "/workspace/bbva_work"
    os.makedirs(out, exist_ok=True)
    findings = {}
    with zipfile.ZipFile(apk) as zf:
        names = zf.namelist()
        dexes = [n for n in names if n.endswith(".dex")]
        libs = [n for n in names if n.endswith(".so")]
        print("the APK has %d entries, %d dex files and %d native libraries"
              % (len(names), len(dexes), len(libs)))
        for lib in libs:
            triage_strings(zf.read(lib), lib, findings)
        for dex in dexes:
            data = zf.read(dex)
            triage_strings(data, dex, findings)
            with open(os.path.join(out, dex.replace("/", "_")), "wb") as fh:
                fh.write(data)
        for name in names:
            if name.endswith((".json", ".xml", ".properties", ".txt")) and len(name) < 200:
                try:
                    triage_strings(zf.read(name), name, findings)
                except Exception:
                    pass
    with open(os.path.join(out, "triage_strings.json"), "w") as fh:
        json.dump(findings, fh, indent=2, ensure_ascii=False)
    for name, hits in sorted(findings.items()):
        print("\n== %s" % name)
        for label, needles in hits.items():
            print("   %-14s %s" % (label, ", ".join(needles[:10])))


if __name__ == "__main__":
    main()
