# Wireless Device Battery Monitor

Selected Windows HID code from [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec), commit c46ba83205b33097d26b7e22fb43f7fad679c5ec, licensed under GPLv3 as distributed in LICENSE. Original source comments and protocol attributions are preserved.

Lens integrates the Win32 HID inventory, MCHOSE mouse driver, AULA keyboard driver and a subset of the VGN mouse driver. An extra receiverPercent field distinguishes a receiver's last keyboard reading from a live level during charging.

The VGN adaptation in drivers.h and vgn_client.cpp uses the Da battery query and decoder from upstream [vgn_client.cpp](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/vgn_client.cpp), [vgn_protocol.cpp](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/vgn_protocol.cpp) and [vgn_table.inc](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/vgn_table.inc). Lens limits it to the 3554:FB49 DragonFly F2 Ultra+ receiver, checks the vendor collection and report descriptor, and validates the reply checksum. Only the battery request is sent.

The host validates supported vendor collections before polling. It does not run the upstream installer, tray app, updater, auto-detection, BLE listener, or history service. No vendor driver or kernel component is installed.
