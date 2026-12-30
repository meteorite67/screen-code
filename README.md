<img src="src-tauri/icons/128x128@2x.png" width="96" alt="">

# Screen Code

Read any barcode or QR code on your screen. Press a shortcut, click the code, and what it says is on your clipboard.

Works on Mac and Windows. Everything happens on your computer; nothing is uploaded.

## Use it

1. Press **Control + Option + C** on a Mac, or **Ctrl + Alt + C** on Windows. The codes on your screen are outlined. A dashed outline is something that looks like a code but has not been read yet.
2. Click a code, outlined or not, or drag a box around it. The app searches that spot closely.
3. Paste.

Press **Esc**, right-click, or press the shortcut again to cancel. You can change the shortcut, and have the app open at login, from its icon in the menu bar (Mac) or notification area (Windows). Opening the app again also shows its settings.

## Install

Download the latest version from [Releases](https://github.com/meteorite67/screen-code/releases): the `.dmg` for Mac or the `.exe` for Windows.

The Mac app is signed by its developer but has not been checked by Apple, and the Windows app is not signed. So the first time you open the app:

- **Mac:** open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.
- **Windows:** choose **More info → Run anyway**.

On a Mac, the app also needs **Screen Recording** permission to see the codes. It takes a picture of the screen only when you use the shortcut, keeps it in memory, and never saves it. macOS may ask you to confirm this permission again from time to time, and after you install an update.

## What it reads

| Type | Formats |
| --- | --- |
| 2D | QR Code, Micro QR, rMQR, Data Matrix, Aztec, PDF417, MaxiCode |
| 1D | EAN-13, EAN-8, UPC-A, UPC-E, Code 128, Code 39, Code 93, Codabar, ITF, GS1 DataBar |

Small, sideways and light-on-dark codes work too.

### Codes in photos

Codes in photos are often tilted, curved, blurred, scratched, or lost in shadow and glare. Screen Code looks at the spot you clicked in many different ways (sharpened, evened out, straightened, stretched, averaged along the bars) and compares what it finds. If that is not enough, a second reader compares the grey of the whole code with what each possible number would look like.

A blurred barcode can look like a different valid number, so a barcode is only copied when several of those ways agree. If they do not, you are asked to try again rather than given a guess.

When the bars cannot be read, Screen Code reads the number printed below them, using the text reader built into macOS or Windows:

- **Product numbers** (EAN, UPC) have a check digit, so a misread number is noticed and not copied. The note says "from the printed number".
- **Other labels**, such as serial numbers, have no such check. The text is still copied, but the note asks you to check it.

QR codes on bottles and crumpled paper are bent back into shape by trying many slight bends until the code's own error correction says it is right.

On 569 difficult photos that were not used to tune it, shown at the size a photo viewer would use, version 0.2.0 read 97% on a Mac. Most of those readings (471 of 555) could be compared with a known answer or with what Apple's reader sees in the full-size photo, and all of them were right. Windows gets less help from its system: version 0.1.0 read 87% there, against 92% on a Mac, and 0.2.0 has not been measured there yet. The photos came from public test collections, including [BoofCV's](https://boofcv.org/index.php?title=Performance:QrCode), and are not part of this repository.

If a reflection covers part of the bars, compare the copied number with the printed one: that is where a wrong number is most likely.

If a code is not read, drag a box around it. If that does not help, zoom in on the photo so the code is larger, keep all of it on the screen, and try again. That helps most with dark photos and small codes.

### The copied text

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
| `src-tauri/src/scan/` | Finds and reads codes in a picture. Knows nothing about windows. |
| `src-tauri/examples/photos.rs` | Measures how many of your own test photos are read. |
| `src-tauri/examples/hard/` | Makes up hard photos of codes, with their answers, to measure that with. |
| `src-tauri/src/overlay.rs` | The layer you click on. |
| `src-tauri/src/toast.rs` | The "Copied" note. |
| `src-tauri/src/settings.rs` | The shortcut and the settings window. |
| `src-tauri/src/screens.rs` | Finds the screens and takes their picture. |
| `src-tauri/src/platform.rs` | What Mac and Windows do differently. |
| `ui/` | The pages shown in those windows. |

## Thanks

Codes are read by [zxing-cpp](https://github.com/zxing-cpp/zxing-cpp) (Apache 2.0), with [tapirscan](https://github.com/kleinicke/tapirscan) by Florian Nick (MIT) for the difficult ones, and Apple's Vision framework as another reader on a Mac. The app is built with [Tauri](https://tauri.app). The licenses of the code readers are in [`licenses/`](licenses).

## License

[MIT](LICENSE)
