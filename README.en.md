<p align="center">
  <a href="https://rivadesk.vercel.app/en/index.html"><img src="docs/resim/kapak.webp" alt="Riva Desk: remote desktop on a laptop and a phone"></a>
</p>

<p align="center">
  <a href="https://rivadesk.vercel.app/en/index.html">Website and downloads</a> ·
  <a href="https://rivadesk.vercel.app/en/baglan.html">Connect from your browser</a> ·
  <a href="https://rivadesk.vercel.app/en/yardim.html">Help</a> ·
  <a href="README.md">Türkçe</a>
</p>

# Riva Desk

A remote desktop program written in Rust for Windows, macOS, Linux and Android. The same program works on
both sides, and you can also connect from a browser without installing anything. No account, no time limit.

1. Open Riva Desk on both devices.
2. Enter the other side's 9-digit ID and password and press **Connect**.
3. Once the other side accepts, its screen opens.

## Features

- Up to 60 fps VP9 video, 480p to original resolution, adapted to your connection
- Two-way file and folder transfer, printing a remote document on your own printer
- Clipboard, sound (Windows, Linux and Android 10+), chat, session recording
- Drawing on the other screen, several monitors, full screen, watch only
- Lock, restart, shut down, wake on LAN, unattended access with a permanent password
- Blanking the other screen (off by default, allowed only from Settings on that computer)
- Connecting from a computer to an Android phone and the other way round
- Automatic reconnection and in-app updates verified with SHA-256
- English and Turkish

## Security

Connections are end-to-end encrypted (SPAKE2 handshake, ChaCha20-Poly1305). The password never travels over
the network, and nobody sees your screen until you accept. Devices connect directly when they can; otherwise
the encrypted traffic goes through iroh's public relays, which can't read it.

## Limits

- The programs aren't signed by Microsoft or Apple yet, so the system warns at first launch.
- The macOS version is cross-compiled and hasn't been tried on a real Mac.
- A Mac can't share its sound and its screen can't be drawn on. On Wayland, drawing and blanking don't work.
- There is no iPhone app and no virtual printer driver. Ctrl+Alt+Del can't be sent.

The code, comments and developer notes are in Turkish: [docs/gelistirme.md](docs/gelistirme.md).
