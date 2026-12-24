# Microsoft Store

```powershell
powershell -ExecutionPolicy Bypass -File packaging\store.ps1
```

This runs `release.ps1` and makes `target\dist\Aurex-<version>-store.msix`. It needs the Windows SDK.
Upload the file in Partner Center as it is: the Store signs it. For that reason it can't be installed by hand.

The Store refuses versions that start with 0, so the number there is one higher at the front: Aurex 0.1.0 is 1.1.0.0.

To try the unpacked package, turn on Developer Mode in Windows, quit any other Aurex, and run:

```powershell
Add-AppxPackage -Register target\dist\store\AppxManifest.xml
```

## What is different from the setup version

- Settings are in the package's own folder. The first start copies them from `%APPDATA%\Aurex` if they exist there.
- "Start when I sign in" is a Windows startup task, which also shows in Task Manager.
- The Store installs updates, and removing Aurex removes its settings.

## Listing

**Name:** Aurex Lighting

**Category:** Utilities & tools

**Privacy policy:** https://github.com/whydnxx/aurex/blob/main/PRIVACY.md

**Website:** https://github.com/whydnxx/aurex

**Screenshots:** the files in [screenshots](screenshots), in the order of their numbers. They show sample devices only,
so no maker's logo is in them.

**Short description**

> One app for the RGB lighting in your computer, whatever the brand.

**Description**

> Aurex controls the RGB lighting in your computer from one place. Stack effects in layers, see them on a
> picture of a desk, and save them as profiles.
>
> - Effects that move, react to sound or follow your key presses
> - A studio with layers, colors, speed and direction
> - A layout page that puts your devices where they stand, so effects flow from one to the next
> - Profiles that switch by time of day, with a program, or when you step away
> - A small panel next to the clock
>
> What it can drive:
>
> - ASUS Aura motherboards and their 5 V headers over USB
> - Devices that follow the HID LampArray standard (Windows Dynamic Lighting)
> - USB devices described by a device pack
> - Other devices through OpenRGB, a separate free program that has to be running
>
> So far only an ASUS Aura motherboard (TUF GAMING B650M-E WIFI) was tested with real hardware. Lights on
> memory sticks only work through OpenRGB.
>
> Aurex only sends live colors and saves nothing to your devices. It collects no data. It is free
> software under the GNU GPL v3, and its source code is on GitHub.
>
> Aurex is not made or endorsed by the makers of the hardware it controls.

**Why it needs `runFullTrust`** (Submission options)

> Aurex is a Win32 desktop app. It needs full trust to send colors to USB HID lighting devices, to capture
> the computer's own sound output for effects that follow sound, to see which programs are running so that
> profiles can switch with them, and to show an icon in the notification area. It runs without administrator
> rights. Only if the person presses the button to stop the ASUS LightingService, which writes to the same
> device, does Windows ask for permission to stop that service until the next restart.

**Notes for certification**

> No account or special hardware is needed. To try Aurex without lighting hardware, open Settings and turn
> on "Show sample devices". Closing the window keeps Aurex next to the clock; choose Quit there to end it.
