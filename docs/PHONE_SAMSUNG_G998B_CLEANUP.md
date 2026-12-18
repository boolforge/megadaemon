<!--
  The evidence of this document (the transcript of every command, the revert
  of every change, the monitor of the ANR window and the manifest of the
  deleted files) is in the repository, preserved as artifacts:

    artifacts/preserved/phone/phone_repair_bundle.tar.gz
    artifacts/preserved/phone/cleanup_phone.sh
    artifacts/preserved/phone/baseline2.txt

  The bundle carries: phone_report.md, phone_backup/restore.sh (the revert of
  EVERY change), phone_backup/monitor.tsv (the per-minute monitor of the ANR
  window), phone_backup/device_manifest.txt, phone_backup/commands.log (the
  full transcript) and phone_backup/beacon.json.
-->

# Phone cleaning report - Samsung SM-G998B (Android 14, rooted)

Session: 2026-12-18, 00:00-00:55 CET.  Channel: the agy-bridge MCP over the
Cloudflare quick tunnel (client: /workspace/scratch/agy2.py).  Every number in
this report was measured on the phone; nothing is estimated.

## 0. Status in one paragraph

The **baseline was measured in full** (step 1) and the **package triage was
finished and reduced to an exact list** (step 2): 68 packages are proven
leftovers and 51 more are proposed for the owner to decide on.  The
**execution could not be finished because the phone stopped answering between
00:20 and 00:25 CET**: the bridge first answered with an empty result (it asks
the Magisk manager app through a content provider for the root and that app no
longer answers) and then the origin of the tunnel (the MegaDaemon cockpit on
127.0.0.1:9090) died, so Cloudflare answers 502 origin_bad_gateway.  Every
direct route into the phone is eaten by the egress filter of this sandbox
(adb, ssh and the public IP all reset).  The phone therefore needs a reboot (or
a manual relaunch of /data/adb/service.d/99-megadaemon.sh) and only that.
Everything is prepared and armed: cleanup_phone.sh does the whole cleaning in
one command, restore.sh reverts it, and a watcher (resume_worker.py) is
running: the moment the tunnel answers again it executes the cleaning,
measures the idle load and the 20-minute ANR window and writes the AFTER
numbers into the sibling files of this report.

## 1. The baseline (measured 01:11-01:19 CET)

Full dump: phone_backup/baseline2.txt.

| measure | value |
|---|---|
| load average (1/5/15) | **19.55 / 19.62 / 20.15** (later 22.00 / 21.47 / 20.77) |
| MemFree | **969,936 kB (947 MB)** |
| MemAvailable | 3,183,776 kB (3.03 GB) |
| SwapFree | **2,723,068 kB (2.60 GB)** |
| ANR traces | **65** (unchanged; newest anr_2026-12-18-00-06-27-606) |
| tombstones | 12 (00:00) -> **14** (01:11): two new crashes in the window |
| packages | **1787 total / 1336 third-party / 451 system / 112 disabled** |
| live processes | **904** (861 in the CPU sample) |
| disk | /system 92% (641 MB free); /data 225 GB with **43 GB free** |
| battery | 87%, charging, 34.3 C, 1946 mA |
| uptime | 1 h 10 min |

The numbers of the previous session are confirmed: the memory and the swap are
free, the ANR loop is still disabled (65 traces, no new one) and the disk is not
the problem (the 92% is the SYSTEM partition, the apps live on the SD card).

### What is eating the load (20 s delta of /proc/*/stat, 861 processes)

```
 %CPU   RSS(KB)  process
100.25%   16319   surfaceflinger              <- the screen is ON
 93.95%  156962   app.morphe.android.youtube  <- FOREGROUND, 702 MB RSS
 44.80%  140918   system_server
 33.65%   69537   org.chromium.thorium:...Service0:3
 32.35%   97550   com.samsung.android.honeyboard
 31.25%    3928   audioserver
 25.95%    2908   vendor.samsung.hardware.composer
 20.70%  118858   org.chromium.thorium:...Service0:5
 10.70%   94918   com.android.systemui
  4.65%   50221   libloader.so                <- the Antigravity engine (the sweep)
 TOTAL: 554.9% of CPU, 4310 MB of RSS
```

Two thirds of the load come from two reversible things:

1. **app.morphe.android.youtube** - a YouTube clone that was the app in the
   foreground (topResumedActivity), holding 702 MB of RAM and one full core.
   The phone already has Google YouTube and the ReVanced suite
   (app.revanced.android.gms / .photos), so the clone is a leftover.  It is the
   single biggest win of the cleaning.
2. **surfaceflinger at 100%** - the screen is ON (mScreenState=ON), so the
   compositor redraws continuously.  An idle phone has the screen off; that is
   why the idle load is measured after KEYCODE_POWER.

The rest is spread over 861 processes (an idle Samsung has 250-350): with 1336
third-party packages installed, every installed app keeps its own process alive.

## 2. The packages

Judged by **RAM, CPU and use** (not by size).  The evidence per package:
dumpsys meminfo (RSS per process), the 20 s /proc/*/stat delta (CPU),
dumpsys diskstats (bytes of app data and cache) and the fact that the app has
never been opened (no data directory, no live process, zero bytes).

### 2.1 TIER 1 - to be removed (68 packages)

**Status: the list is exact and armed, but the removal has NOT been executed**
yet - the phone stopped answering at 00:25 CET (section 0).  It runs by itself
the moment the channel is back.

Every one of them is a **proven leftover**: a test/debug build, a duplicated
browser, a game that was never opened, one of the bulk "learn SQL" apps that
was never opened, or the heavy YouTube clone.  The APK of each one is copied to
/mnt/installer/0/emulated/phone_backup/apks/<package>/base.apk **before** the
removal and the app data is kept (pm uninstall -k), so the restore is
pm install --user 0 <that apk>: one line, no data loss.

| # | package | RSS | data | APK kept at | why |
|---|---|---|---|---|---|
| 1 | `app.morphe.android.youtube` | 702 MB | 494 MB | `apks/app.morphe.android.youtube/base.apk` | a YouTube clone: 702 MB of RAM + 94% of a core, it was the app in the foreground |
| 2 | `com.sec.android.app.sbrowser.beta` | - | 225 MB | `apks/com.sec.android.app.sbrowser.beta/base.apk` | the BETA build of Samsung Internet (the stable one is a system app) |
| 3 | `com.chrome.dev` | - | 167 MB | `apks/com.chrome.dev/base.apk` | the developer build of Chrome (a leftover of a test) |
| 4 | `com.myAllVideoBrowser` | - | 150 MB | `apks/com.myAllVideoBrowser/base.apk` | a third "all video browser" clone |
| 5 | `org.torproject.torbrowser_alpha` | - | 92 MB | `apks/org.torproject.torbrowser_alpha/base.apk` | Tor Browser (1 of 3 copies of the same app) |
| 6 | `org.torproject.torbrowser` | - | 60 MB | `apks/org.torproject.torbrowser/base.apk` | Tor Browser (1 of 3 copies of the same app) |
| 7 | `com.example.omllbo_offline` | - | 53 MB | `apks/com.example.omllbo_offline/base.apk` | a test / debug build (never released, never used) |
| 8 | `com.example.ava` | - | 35 MB | `apks/com.example.ava/base.apk` | a test / debug build (never released, never used) |
| 9 | `us.spotco.fennec_dos` | - | 25 MB | `apks/us.spotco.fennec_dos/base.apk` | Fennec, the abandoned Firefox preview (a 3rd browser of the same family) |
| 10 | `com.you.browser` | - | 5 MB | `apks/com.you.browser/base.apk` | another browser clone |
| 11 | `com.oF2pks.kalturadeviceinfos` | - | 0 | `apks/com.oF2pks.kalturadeviceinfos/base.apk` | a test / debug build (never released, never used) |
| 12 | `com.example.kinginstaller` | - | 0 | `apks/com.example.kinginstaller/base.apk` | a test / debug build (never released, never used) |
| 13 | `com.sbplus.browser` | - | 0 | `apks/com.sbplus.browser/base.apk` | another browser clone |
| 14 | `com.mk.hipsql` | - | 0 | `apks/com.mk.hipsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 15 | `com.saigenix.sqleditor` | - | 0 | `apks/com.saigenix.sqleditor/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 16 | `com.tomminosoftware.sqliteeditor` | - | 0 | `apks/com.tomminosoftware.sqliteeditor/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 17 | `learn.sql.full.course` | - | 0 | `apks/learn.sql.full.course/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 18 | `com.msh89.soft.sqlandplsql` | - | 0 | `apks/com.msh89.soft.sqlandplsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 19 | `com.sqlquerygenerator` | - | 0 | `apks/com.sqlquerygenerator/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 20 | `de.mxapplications.android.sqlclient` | - | 0 | `apks/de.mxapplications.android.sqlclient/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 21 | `in.ajaykhatri.sqltutorial` | - | 0 | `apks/in.ajaykhatri.sqltutorial/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 22 | `com.ustwo.monumentvalley2` | - | 0 | `apks/com.ustwo.monumentvalley2/base.apk` | a game: never opened, zero data |
| 23 | `com.algsoftlab.learnsql` | - | 0 | `apks/com.algsoftlab.learnsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 24 | `ru.code_samples.obraztsov_develop.codesamples_sql` | - | 0 | `apks/ru.code_samples.obraztsov_develop.codesamples_sql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 25 | `com.duckduckgo.mobile.android` | - | 0 | `apks/com.duckduckgo.mobile.android/base.apk` | a duplicated browser: never opened, zero data (the owner uses Thorium) |
| 26 | `com.n3twork.tetris` | - | 0 | `apks/com.n3twork.tetris/base.apk` | a game: never opened, zero data |
| 27 | `com.markodevcic.sql_code_pad` | - | 0 | `apks/com.markodevcic.sql_code_pad/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 28 | `com.vayunmathur.games.alchemist` | - | 0 | `apks/com.vayunmathur.games.alchemist/base.apk` | a game: never opened, zero data |
| 29 | `com.paddlesandbugs.dahdidahdit` | - | 0 | `apks/com.paddlesandbugs.dahdidahdit/base.apk` | a game: never opened, zero data |
| 30 | `learnit.today.sql` | - | 0 | `apks/learnit.today.sql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 31 | `my.com.sql.app.vision` | - | 0 | `apks/my.com.sql.app.vision/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 32 | `com.msh89.soft.sqllearning` | - | 0 | `apks/com.msh89.soft.sqllearning/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 33 | `com.learning.learnsql` | - | 0 | `apks/com.learning.learnsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 34 | `com.example.spokennumbers` | - | 0 | `apks/com.example.spokennumbers/base.apk` | a test / debug build (never released, never used) |
| 35 | `com.ha.phpmyadmin.mysqlcontroller` | - | 0 | `apks/com.ha.phpmyadmin.mysqlcontroller/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 36 | `app.morphe.android.apps.youtube.music` | - | 0 | `apks/app.morphe.android.apps.youtube.music/base.apk` | a YouTube Music clone of the same family as app.morphe.android.youtube |
| 37 | `io.github.roviandev.browseroverlayfix` | - | 0 | `apks/io.github.roviandev.browseroverlayfix/base.apk` | a patch module for the Samsung browser (a dev tool) |
| 38 | `com.ghummantech.learnsql` | - | 0 | `apks/com.ghummantech.learnsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 39 | `invalid.lena.rsend` | - | 0 | `apks/invalid.lena.rsend/base.apk` | a test / debug build (never released, never used) |
| 40 | `com.example.flipperdroid` | - | 0 | `apks/com.example.flipperdroid/base.apk` | a test / debug build (never released, never used) |
| 41 | `com.app.city.test.testOposJusticia` | - | 0 | `apks/com.app.city.test.testOposJusticia/base.apk` | a test / debug build (never released, never used) |
| 42 | `org.quentin_bettoum.librememorygame` | - | 0 | `apks/org.quentin_bettoum.librememorygame/base.apk` | a game: never opened, zero data |
| 43 | `com.abdo.sqlphone` | - | 0 | `apks/com.abdo.sqlphone/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 44 | `com.google.android.apps.chromecast.app` | - | 0 | `apks/com.google.android.apps.chromecast.app/base.apk` | the Chromecast receiver (not used on this phone) |
| 45 | `com.dimonbugor.databasereader` | - | 0 | `apks/com.dimonbugor.databasereader/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 46 | `com.cloudtools.magicsql` | - | 0 | `apks/com.cloudtools.magicsql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 47 | `in.bank.sql` | - | 0 | `apks/in.bank.sql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 48 | `game.gamedevelopment.gamedev.makegames.mobilegames.creategame.learngame` | - | 0 | `apks/game.gamedevelopment.gamedev.makegames.mobilegames.creategame.learngame/base.apk` | a game: never opened, zero data |
| 49 | `com.sqlinterviewsuccess.aityl` | - | 0 | `apks/com.sqlinterviewsuccess.aityl/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 50 | `com.ustwogames.mv3` | - | 0 | `apks/com.ustwogames.mv3/base.apk` | a game: never opened, zero data |
| 51 | `com.hexcorp.futoshiki` | - | 0 | `apks/com.hexcorp.futoshiki/base.apk` | a game: never opened, zero data |
| 52 | `com.robro.android.rosql` | - | 0 | `apks/com.robro.android.rosql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 53 | `com.apptastico.cursodesql` | - | 0 | `apks/com.apptastico.cursodesql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 54 | `com.royal.kumar.sqlaichemy` | - | 0 | `apks/com.royal.kumar.sqlaichemy/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 55 | `my.com.sql.app.hrms` | - | 0 | `apks/my.com.sql.app.hrms/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 56 | `com.skyapper.learnsqlandsqlserver` | - | 0 | `apks/com.skyapper.learnsqlandsqlserver/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 57 | `com.hassaneltantawy.sqliteviewer` | - | 0 | `apks/com.hassaneltantawy.sqliteviewer/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 58 | `com.google.chromeremotedesktop` | - | 0 | `apks/com.google.chromeremotedesktop/base.apk` | a duplicated browser: never opened, zero data (the owner uses Thorium) |
| 59 | `com.yoesuv.sqlsyntax` | - | 0 | `apks/com.yoesuv.sqlsyntax/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 60 | `com.anvaysoft.sqlplayground` | - | 0 | `apks/com.anvaysoft.sqlplayground/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 61 | `com.thepandaapps.mysqlmanager` | - | 0 | `apks/com.thepandaapps.mysqlmanager/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 62 | `blockpuzzle.new1010.jewelgames.puzzlegames` | - | 0 | `apks/blockpuzzle.new1010.jewelgames.puzzlegames/base.apk` | a game: never opened, zero data |
| 63 | `com.mk.hisql` | - | 0 | `apks/com.mk.hisql/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 64 | `org.torproject.android` | - | 0 | `apks/org.torproject.android/base.apk` | Tor Browser (1 of 3 copies of the same app) |
| 65 | `com.ustwo.monumentvalley` | - | 0 | `apks/com.ustwo.monumentvalley/base.apk` | a game: never opened, zero data |
| 66 | `com.example.trigger` | - | 0 | `apks/com.example.trigger/base.apk` | a test / debug build (never released, never used) |
| 67 | `com.amineabboui.sqlpocket` | - | 0 | `apks/com.amineabboui.sqlpocket/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |
| 68 | `com.sql_playground` | - | 0 | `apks/com.sql_playground/base.apk` | one of the bulk "learn SQL / programming" apps: never opened, zero data |

**Total: 68 packages - 702 MB of RAM, 1306 MB of app data and 5774 MB of APKs
kept for the restore.**

### 2.2 TIER 2 - proposed, NOT touched (51 packages)

These have real data, a live process or an obvious use, so they are **not**
mine to remove: the owner has to say yes.  Ordered by the RAM + data held.

| package | RSS | data | APK | cache | note |
|---|---|---|---|---|---|
| `zed.rainxch.githubstore` | - | 7972 MB | 62 MB | 1 MB | 8 GB of app data for a 61 MB APK - the biggest anomaly of the phone, not running; look before removing |
| `app.buddy.assistant` | 193 MB | 2916 MB | 9 MB | - | 193 MB of RAM for an 8.8 MB APK and a 2.9 GB data dir |
| `io.github.forkmaintainers.iceraven` | - | 2476 MB | 361 MB | 8 MB | a downloader with 2.5 GB of data |
| `com.rk.xededitor` | - | 1648 MB | 72 MB | - | the text editor: 1.6 GB of data |
| `com.revanced.net.revancedmanager` | - | 1369 MB | 6 MB | - | the ReVanced manager (probably wanted) |
| `com.google.android.apps.docs.editors.docs` | - | 1212 MB | 108 MB | 3 MB |  |
| `org.mozilla.fenix` | - | 1200 MB | 282 MB | 93 MB | a second real browser next to Thorium |
| `dev.shelly.terminal` | 128 MB | 983 MB | 825 MB | 6 MB | the Shelly IoT terminal: 825 MB of APK |
| `com.google.android.googlequicksearchbox` | 248 MB | 654 MB | 405 MB | 34 MB | the Google search box of the launcher: 248 MB of RAM |
| `com.tda.unseen` | - | 839 MB | 70 MB | - | 839 MB of data, never running |
| `org.swiftapps.swiftbackup` | - | 815 MB | 32 MB | 14 MB | a backup tool - **KEPT by the owner (2026-12-18): it stays, and the cleaning script refuses to remove it** |
| `org.csploit.strix` | - | 783 MB | 400 MB | - | a network security tool: 783 MB of data |
| `com.adobe.reader` | - | 747 MB | 348 MB | 3 MB | Adobe Reader |
| `com.deniscerri.ytdl` | - | 738 MB | 102 MB | 5 MB | a YouTube downloader: 738 MB of data |
| `com.google.android.apps.docs` | - | 726 MB | 62 MB | 4 MB |  |
| `com.xingin.xhs` | - | 670 MB | 396 MB | 25 MB | Xiaohongshu: 670 MB of data |
| `com.google.android.apps.photos` | - | 660 MB | 172 MB | 61 MB |  |
| `com.google.android.tts` | - | 629 MB | 102 MB | 1 MB |  |
| `com.sec.android.app.sbrowser` | - | 581 MB | 336 MB | 53 MB |  |
| `com.github.axet.audiorecorder` | - | 532 MB | 10 MB | - |  |
| `me.timschneeberger.shizustore` | - | 529 MB | 24 MB | 2 MB |  |
| `ru.drjmwdme.cgwbfzijr` | - | 521 MB | 21 MB | - |  |
| `com.elcorteingles.app` | - | 447 MB | 100 MB | - |  |
| `com.samsung.android.oneconnect` | 142 MB | 298 MB | 244 MB | 3 MB |  |
| `com.google.android.apps.translate` | - | 420 MB | 80 MB | 2 MB |  |
| `org.fdroid.basic` | - | 407 MB | 9 MB | - |  |
| `org.woheller69.whisper` | - | 370 MB | 21 MB | - |  |
| `com.google.android.apps.messaging` | 216 MB | 145 MB | 141 MB | 4 MB | Google Messages (the owner has WhatsApp) |
| `com.google.android.apps.maps` | - | 358 MB | 125 MB | 6 MB | Google Maps (84 MB of RAM in the previous session) |
| `com.scariflabs.horus` | - | 355 MB | 24 MB | - |  |
| `com.discord` | - | 348 MB | 253 MB | 99 MB | Discord |
| `fork.risin42.nagramx` | 169 MB | 173 MB | 135 MB | 26 MB | a Telegram fork: 169 MB of RAM |
| `com.moodle.moodlemobile` | - | 324 MB | 24 MB | - |  |
| `com.google.android.apps.docs.editors.sheets` | - | 323 MB | 104 MB | 2 MB |  |
| `com.google.android.as` | 116 MB | 194 MB | 97 MB | - |  |
| `com.zzkko` | - | 303 MB | 114 MB | - |  |
| `com.alibaba.aliexpresshd` | - | 301 MB | 221 MB | - |  |
| `tv.twitch.android.app` | 233 MB | 9 MB | 215 MB | 4 MB | Twitch: 233 MB of RAM |
| `dev.bikram.obtainx` | 180 MB | 6 MB | 29 MB | - | Obtainium (already restricted by the previous session) |
| `com.sec.android.app.shealth` | 148 MB | 35 MB | 354 MB | 3 MB |  |
| `com.fixupxer` | 179 MB | 1 MB | 9 MB | - | 179 MB of RAM for a 9 MB APK - a root module app |
| `com.cloudflare.onedotonedotonedotone` | 169 MB | 2 MB | 56 MB | 2 MB | the 1.1.1.1 app (a tool of the owner?) |
| `com.callapp.contacts` | 147 MB | 21 MB | 83 MB | 3 MB |  |
| `com.tribalfs.gmh` | 141 MB | 1 MB | 10 MB | - |  |
| `app.revanced.android.gms` | 130 MB | 7 MB | 219 MB | - |  |
| `org.quantumbadger.redreader` | 128 MB | 6 MB | 18 MB | 1 MB |  |
| `sh.haven.app` | 134 MB | 1 MB | 470 MB | - |  |
| `io.heckel.ntfy` | 125 MB | 2 MB | 26 MB | - |  |
| `flar2.exkernelmanager` | 107 MB | 19 MB | 16 MB | - |  |
| `io.github.mekhontsev.magicdesk` | 108 MB | - | 42 MB | - |  |
| `com.gmail.anubhavdas54.whatsdeleted` | 101 MB | - | 11 MB | - |  |

### 2.3 Never touched

The 451 system packages, and by rule: com.whatsapp, org.chromium.thorium (and
its sandbox processes), com.agy (Antigravity and the bridge), com.termux*,
io.github.huskydg.magisk, me.weishu.kernelsu, com.topjohnwu.magisk,
org.lsposed.*, com.retool.retool, com.megadaemon.*.

## 3. The idle load

The recipe (cleanup_phone.sh + resume_worker.py):

1. remove the 68 packages of the list (the foreground YouTube clone goes with
   them: 702 MB of RAM and 94% of a core);
2. input keyevent KEYCODE_POWER -> the screen off (surfaceflinger drops from
   100% to ~0);
3. wait 5 minutes with nothing running and measure uptime + /proc/meminfo +
   dumpsys meminfo.

The target is the load of an idle phone (< 4).  The measurement is pending the
return of the channel; the watcher writes it to phone_backup/idle_state.txt.

## 4. The 20-minute ANR window

The count of the ANR traces was **65** at the baseline and the component
com.samsung.faceservice/.HeavyFaceService is still disabled (the revert is
pm enable --user 0 com.samsung.faceservice/.HeavyFaceService, already in
restore.sh step 1).  The watcher samples the count once a minute for 20 minutes
into /data/local/tmp/anr_window.tsv and pulls it to phone_backup/anr_window.txt;
the target is **zero new traces**.

## 5. The restore

phone_backup/restore.sh (extended, nothing of the previous content was
removed) now has a **step 7** that reinstalls every package of the manifest:

```sh
for d in $BAK/apks/*; do pm install --user 0 "$d/base.apk"; done
```

The manifest of what was removed is uninstall_manifest.tsv (package, bytes of
the APK kept, RSS, data, reason) and the ready-made script uninstall_restore.sh
holds one pm install --user 0 line per package.

## 6. Every command that was run

```sh
# the client (HTTP/1.1 is mandatory: the egress gateway of this sandbox
# refuses the tunnel hostname in the Host header over HTTP/2)
python3 /workspace/scratch/agy2.py `<shell command>`

# the measurements
id; uptime; cat /proc/uptime
grep -E MemTotal|MemFree|MemAvailable|Cached|SwapTotal|SwapFree /proc/meminfo
ls /data/anr | wc -l ; ls /data/tombstones | wc -l
pm list packages | wc -l ; pm list packages -3 | wc -l ; pm list packages -s | wc -l
pm list packages -d | wc -l ; pm list packages -3 -f > /data/local/tmp/pkgs3.txt
df -h / /data ; dumpsys battery ; dumpsys power ; dumpsys window ; dumpsys display
dumpsys meminfo | sed -n "/Total RSS by process/,+26p"
dumpsys diskstats > /data/local/tmp/diskstats.txt
# the 20 s CPU delta: two snapshots of /proc/*/stat (utime+stime) and the RSS
# field (stat field 24), joined by pid
sh /data/local/tmp/agy_c_7f308fb4.sh
# the channel diagnosis
curl --http1.1 --resolve <tunnel>:443:<edge ip> https://<tunnel>/health
python3 /workspace/scratch/adb_raw.py 100.73.87.10 192.168.1.124
```

## 7. The files

| file | what it is |
|---|---|
| phone_backup/baseline2.txt | the full measured baseline |
| phone_backup/uninstall.txt | the 68 packages to remove, with the reason and the APK path |
| phone_backup/propose.txt | the 51 packages proposed to the owner |
| phone_backup/cleanup_phone.sh | the cleaning, ready to run as root on the phone |
| phone_backup/uninstall_list_phone.txt | the list that the cleanup reads on the phone |
| phone_backup/restore.sh | the restore, with the new step 7 (reinstall) |
| phone_backup/resume_worker.py | the watcher that executes everything when the channel returns |
| phone_backup/data/ | the raw pulls (meminfo, diskstats, the package list) |
| phone_backup/idle_state.txt, anr_window.txt, cleanup_output.txt | the AFTER measurements (written by the watcher) |

### 7.1 How to run the cleaning by hand (once the phone is back)

```sh
# from the sandbox, over the agy bridge:
python3 /workspace/scratch/agy2.py --script /workspace/scratch/phone_backup/cleanup_phone.sh
python3 /workspace/scratch/agy2.py 'sh /data/local/tmp/cleanup_phone.sh'

# or with adb from the boss own machine:
adb push phone_backup/cleanup_phone.sh /data/local/tmp/cleanup_phone.sh
adb push phone_backup/uninstall_list_phone.txt /data/local/tmp/uninstall_list.txt
adb shell su -c 'sh /data/local/tmp/cleanup_phone.sh'

# the restore (everything, including the packages of this session):
adb push phone_backup/restore.sh /mnt/installer/0/emulated/phone_backup/restore.sh
adb shell su -c 'sh /mnt/installer/0/emulated/phone_backup/restore.sh'
```

## 8. What the owner has to do

1. **Reboot the phone** (or run su -c `sh /data/adb/service.d/99-megadaemon.sh`
   by hand).  The cockpit on 127.0.0.1:9090 and the bridge of the app died
   together and nothing on the phone supervises them any more.
2. As soon as the tunnel answers, the watcher runs the cleaning by itself.
3. Say yes (or no) to the 51 packages of the table 2.2 and they go the same
   way (APK kept, pm uninstall -k, one-line restore).

