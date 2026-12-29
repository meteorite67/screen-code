<img src="src-tauri/icons/128x128@2x.png" width="96" alt="">

# Screen Code

Read any barcode or QR code on your screen. Press a shortcut, click the code, and what it says is on your clipboard.

Works on Mac and Windows. Everything happens on your computer; nothing is uploaded.

## Use it

1. Press **Control + Option + C** on a Mac, or **Ctrl + Alt + C** on Windows. The codes on your screen are outlined.
2. Click a code.
3. Paste.

Press **Esc**, right-click, or press the shortcut again to cancel. You can change the shortcut, and have the app open at login, from its icon in the menu bar (Mac) or notification area (Windows). Opening the app again also shows its settings.

## Install

Download the latest version from [Releases](https://github.com/meteorite67/screen-code/releases): the `.dmg` for Mac or the `.exe` for Windows.

These downloads are not yet signed with Apple or Microsoft, so the first time you open the app:

- **Mac:** open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.
- **Windows:** choose **More info → Run anyway**.

On a Mac, the app also needs **Screen Recording** permission to see the codes. It takes a picture of the screen only when you use the shortcut, keeps it in memory, and never saves it. macOS may ask you to confirm this permission again from time to time, and after you install an update.

## What it reads

| Type | Formats |
| --- | --- |
| 2D | QR Code, Micro QR, rMQR, Data Matrix, Aztec, PDF417, MaxiCode |
| 1D | EAN-13, EAN-8, UPC-A, UPC-E, Code 128, Code 39, Code 93, Codabar, ITF, GS1 DataBar |

Small, sideways and light-on-dark codes work too. Two things to know about the copied text:

- UPC barcodes are copied with the digits printed on the label (12 for UPC-A, 8 for UPC-E).
- Codes that hold raw bytes instead of text are copied as hexadecimal.

## Build it yourself

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org), [CMake](https://cmake.org) and, on Windows, the Visual Studio C++ build tools.

```sh
npm install
npm run dev     # run it
npm test        # test the code reading
npm run build   # make the app and installer
```

| Where | What |
| --- | --- |
| `src-tauri/src/scan.rs` | Finds and reads codes in a picture. Knows nothing about windows. |
| `src-tauri/src/overlay.rs` | The layer you click on. |
| `src-tauri/src/toast.rs` | The "Copied" note. |
| `src-tauri/src/settings.rs` | The shortcut and the settings window. |
| `src-tauri/src/screens.rs` | Finds the screens and takes their picture. |
| `src-tauri/src/platform.rs` | What Mac and Windows do differently. |
| `ui/` | The pages shown in those windows. |

## Thanks

Codes are read by [zxing-cpp](https://github.com/zxing-cpp/zxing-cpp) (Apache 2.0). The app is built with [Tauri](https://tauri.app).

## License

[MIT](LICENSE)
