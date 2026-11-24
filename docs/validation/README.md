# Validation logs

Current acceptance results, reproduction and limitations are indexed in [../acceptance/README.md](../acceptance/README.md). These are logs from the resumed execution. The exact source checkpoint and its 270 file hashes were restored before applying and verifying post-checkpoint changes.

An initially incomplete temporary Chromium installation lacked its matching ICU resources; that test setup was repaired and actual browser tests were rerun. No browser test was disabled or weakened to obtain a pass. The signal test also requires a live DevTools handshake before interruption.

Full raw reports and transient browser files can be regenerated with the acceptance scripts. Chromium and local debug executables are not distributed.
