# Wireless Device Battery Monitor

Selected Windows HID code from [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec), commit c46ba83205b33097d26b7e22fb43f7fad679c5ec, licensed under GPLv3 as distributed in LICENSE. Original source comments and protocol attributions are preserved.

LumaDesk integrates the Win32 HID inventory, MCHOSE mouse driver, and AULA keyboard driver. The only local change to the imported files is an extra receiverPercent field for showing a non-live keyboard reading during charging. The host validates the two supported vendor collections before calling the drivers. It does not run the upstream installer, tray app, updater, auto-detection, BLE listener, or history service. No vendor driver or kernel component is installed.
