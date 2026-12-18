#!/usr/bin/env python3
"""bbva_triage.py - the triage of a banking APK: what does it check for root?

It finds the app BY ITSELF when no file is given (the installed one on the
phone), reads the strings of its DEX and of its native libraries, and prints
the indicators of a rooted phone.  The strings live in the string pool of the
DEX even when the code is obfuscated, so this first pass needs no decompiler.

Usage:
  bbva_triage.py                      # the installed app of the phone
  bbva_triage.py <apk> [<apk> ...]    # the files you want
  bbva_triage.py com.bbva.bbvacontigo # any package of the phone
"""
import glob
import json
import os
import re
import subprocess
import sys
import zipfile

INDICATORS = [
    ("su binary", ["/system/bin/su", "/system/xbin/su", "/sbin/su", "/su",
                   "/system/sd/xbin/su", "/su/bin/su", "/debug_ramdisk/su",
                   "/data/adb/ksu/bin/su", "/data/adb/magisk", "/data/adb/modules",
                   "which su", "/su"]),
    ("magisk", ["magisk", "Magisk", "MAGISK", "com.topjohnwu.magisk", "shamiko",
                "Shamiko", "zygisk", "Zygisk", "denylist", "DenyList",
                "com.derpfest.zygisk", "com.rainxch.zed"]),
    ("kernel su", ["kernelsu", "KernelSU", "ksud", "kernelSU", "me.weishu.kernelsu",
                   "com.rifsxd.ksunext", "SukiSU", "APatch", "apatch", "kernelsu_next",
                   "ksu.cert", "ksu_version"]),
    ("superuser", ["supersu", "SuperSU", "eu.chainfire.supersu", "com.noshufou.android.su",
                   "com.thirdparty.superuser", "topjohnwu", "busybox", "BusyBox"]),
    ("build props", ["ro.debuggable", "ro.build.tags", "ro.secure", "test-keys",
                     "ro.boot.flash.locked", "ro.boot.verifiedbootstate", "orange.state",
                     "ro.build.type", "ro.product.device", "ro.build.fingerprint",
                     "ro.boot.bootloader", "ro.boot.vbmem.device"]),
    ("mounts", ["/proc/mounts", "/proc/self/mounts", "magisk_patches", "tmpfs /sbin",
                "/dev/.magisk", "overlay", "worker", "/proc/self/mountinfo",
                "/data/adb"]),
    ("process", ["/proc/self/attr", "/proc/self/status", "TracerPid", "ro.kernel.qemu",
                 "/proc/version", "/proc/sys/kernel/random/boot_id", "/proc/net/unix"]),
    ("attestation", ["playintegrity", "PlayIntegrity", "safetynet", "SafetyNet",
                     "attest", "Attest", "deviceIntegrity", "MEETS_DEVICE_INTEGRITY",
                     "MEETS_BASIC_INTEGRITY", "appIntegrity", "AppIntegrity",
                     "IntegrityManager", "IntegrityTokenRequest",
                     "safetynet_attestation", "hardware attestation"]),
    ("selinux", ["u:r:su:s0", "u:r:magisk:s0", "permissive", "getenforce",
                 "u:r:kernel:s0"]),
    ("packages", ["com.topjohnwu.magisk", "com.knoxplatform", "de.robv.android.xposed",
                  "org.lsposed", "com.rifsxd.ksunext", "io.github.huskydg.magisk",
                  "com.samsung.android.knox.securefolder"]),
]


def find_installed(pkg):
    """The APK (and its splits) of an installed package.

    /data/app is NOT listable by an app (0751 root:system), so the package
    manager is the one that has to answer: "pm path <pkg>" prints the files.
    The glob is only the fallback for a root shell.
    """
    found = []
    pm = "/system/bin/pm"
    if os.path.exists(pm):
        try:
            out = subprocess.run([pm, "path", pkg], stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, timeout=60).stdout.decode()
            for line in out.splitlines():
                if line.startswith("package:"):
                    path = line.split(":", 1)[1].strip()
                    if path and os.path.exists(path):
                        found.append(path)
        except Exception:
            pass
    if not found:
        for base in sorted(glob.glob("/data/app/*/" + pkg + "-*")):
            for apk in sorted(glob.glob(base + "/*.apk")):
                found.append(apk)
    return found


def installed_packages(needle=""):
    """The packages of the phone, through the package manager."""
    pm = "/system/bin/pm"
    out = []
    if not os.path.exists(pm):
        return out
    try:
        res = subprocess.run([pm, "list", "packages"], stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, timeout=90).stdout.decode()
        for line in res.splitlines():
            line = line.strip()
            if line.startswith("package:"):
                name = line.split(":", 1)[1]
                if not needle or needle.lower() in name.lower():
                    out.append(name)
    except Exception:
        pass
    return out


def triage_strings(blob, name, findings):
    hits = {}
    for label, needles in INDICATORS:
        found = [n for n in needles if n.encode() in blob]
        if found:
            hits[label] = found
    if hits:
        findings.setdefault(name, {}).update(hits)
    return hits


def scan(apk, findings):
    with zipfile.ZipFile(apk) as zf:
        names = zf.namelist()
        dexes = [n for n in names if n.endswith(".dex")]
        libs = [n for n in names if n.endswith(".so")]
        print("\n== %s" % apk)
        print("   %d entries, %d dex files, %d native libraries, %d assets"
              % (len(names), len(dexes), len(libs),
                 len([n for n in names if n.startswith("assets/")])))
        for lib in libs:
            triage_strings(zf.read(lib), lib, findings)
        for dex in dexes:
            triage_strings(zf.read(dex), dex, findings)
        for name in names:
            if name.endswith((".json", ".xml", ".properties", ".txt")) and len(name) < 300:
                try:
                    triage_strings(zf.read(name), name, findings)
                except Exception:
                    pass


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    pkg = "com.bbva.bbvacontigo"
    apks = []
    if not args:
        apks = find_installed(pkg)
        if not apks:
            print("no APK found for %s on this phone" % pkg)
            if os.geteuid() != 0:
                print("   (this shell is not root: /data/app is unreadable to an app)")
                print("   run it as root:  su -c 'python3 %s'" % os.path.abspath(__file__))
            print("   the packages that look like a bank:")
            for name in installed_packages():
                if re.search(r"bbva|banco|bank|caixa|santander|revo", name, re.I):
                    print("      %s" % name)
            return 2
    else:
        for arg in args:
            if arg.count(".") >= 2 and "/" not in arg:
                found = find_installed(arg)
                apks.extend(found or [arg])
                pkg = arg
            else:
                apks.append(arg)
    findings = {}
    for apk in apks:
        if not os.path.exists(apk):
            print("the file does not exist: %s" % apk)
            continue
        scan(apk, findings)
    print("\n=== the indicators, by category ===")
    categories = {}
    for name, hits in findings.items():
        for label, needles in hits.items():
            categories.setdefault(label, set()).update(needles)
    for label in sorted(categories):
        print("   %-14s %s" % (label, ", ".join(sorted(categories[label])[:12])))
    local = {"su binary", "magisk", "kernel su", "superuser", "build props",
             "mounts", "process", "selinux", "packages"}
    found_labels = set(categories)
    print("\n=== the verdict ===")
    print("   the local checks (hideable with the denylist and the modules): %s"
          % (", ".join(sorted(found_labels & local)) or "none"))
    print("   the attestation (not hideable with an unlocked bootloader): %s"
          % (", ".join(sorted(found_labels & {"attestation"})) or "none"))
    # the report goes where the user can read it: /data/local/tmp is 0771
    # root:shell, so an app CANNOT write there
    out = os.path.dirname(os.path.abspath(__file__))
    if not os.access(out, os.W_OK):
        out = os.path.expanduser("~")
    path = os.path.join(out, "bbva_triage.json")
    try:
        with open(path, "w") as fh:
            json.dump(findings, fh, indent=2, ensure_ascii=False)
        print("   the full report: %s" % path)
    except OSError as exc:
        print("   the report could not be written: %s" % exc)
    return 0


if __name__ == "__main__":
    sys.exit(main())
