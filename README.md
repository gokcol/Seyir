# Seyir

Seyir is a native image viewer for macOS and Windows. Open one image and use the arrow keys to browse its neighbors. **Show Folder Browser** opens the thumbnails and selects the image already on screen. In **Focus Mode** and **Floating Controls**, the browser starts hidden and opens from the folder icon on the floating toolbar. Drag the right edge, bottom edge, or lower-right corner to resize it.

- The native menu bar groups commands under **File**, **Edit**, **View**, and **Slideshow**. On macOS, use the system menu bar. On Windows, press **Alt** or choose **More Tools (…) → Show Menu Bar** to reveal it. Choose **View → Hide Menu Bar** to hide it again.
- Open **File** or **More Tools (…) → File** to open an image or folder, save, export, or print. You can also drop an image into the window or open it from Finder or Explorer. The folder browser starts at your home folder and follows the parent of the image you open.
- Click the star beside the current folder name to add or remove it from **Favourites**. Switch between the **Browse** and **Favourites** tabs in the folder browser. Selecting a favourite returns to Browse in that folder. Each saved folder shows its parent path, and lists with more than four favourites include search. Filmstrip offers a compact, scrollable Favourites menu. Use the × beside a folder to remove it from the list. Favourites are remembered across launches.
- **File → Find in This Folder…** (⌘F on Mac or Ctrl+F on Windows) searches image filenames in the current folder. Use ↑ / ↓ to choose a match and Enter to open it. The viewer’s arrows then browse the full folder. Reopening a folder or Favourite selects its last viewed image, including after relaunch. Seyir remembers the 256 most recently viewed folders.
- **File → Recent Images** remembers up to 12 opened images across launches.
- The window title shows the current filename. The status bar shows its position among the folder’s images. In full screen and Floating Controls, a temporary caption shows both. Move the pointer to the lower-left corner to see it again.
- **← / →** browse files in the folder using the selected order. Arrows, swipes, and navigation buttons wrap from last to first and first to last. Turn off **Settings → Playback → Loop folder browsing** to stop at the ends. Slideshow looping has its own setting. The folder sidebar can sort by natural filename order or most recently modified.
- On a touchscreen, press and hold an image with one finger to open its context menu. Lift your finger, then tap a command. Swipe left or right at Fit zoom to browse the next or previous image. Pinch to zoom around your fingers, then drag with one finger to pan a zoomed image.
- **Fit** or **1:1** shows the fitted image or its actual pixels. Zoom from 10% to 1000% with the toolbar or scroll over the image. Drag to pan along any axis where the image extends beyond the viewing area. Each axis stays centered when it fits. Click **Rotate** to turn the image 90° clockwise. Right-click the image and choose **Edit image** for Crop, Resize Image, Light & Color, flips, and Edit in Bediz. Its **Rotation** section groups quarter turns with the fine-angle and reset controls.
- **Edit image → Crop…** offers Free, Original, Square, 4:3 and 16:9 framing. Drag a corner to resize the crop or drag inside to reposition it. Use **Straighten** with the grid to level the image. Turn on **Trim empty corners** to keep the crop inside the rotated image. **Apply Crop** commits the rotation and crop together.
- **Edit image → Resize Image…** changes the working image to a percentage or fits it within custom pixel dimensions, preserving its aspect ratio. Apply the resize as one undoable edit, then use **Save Image** or **Save As…** to write it to disk.
- **Edit image → Light & Color…** previews brightness, contrast, shadows, highlights, warmth, and saturation together. **Auto Enhance** suggests brightness and contrast settings for a color photo. **Auto Greyscale** removes color and adjusts brightness and contrast to suit the image. Fine-tune the sliders or raise saturation for partial color. Hold **Compare** to see the image as it looked when the panel opened. **Reset** returns all six values to zero, **Cancel** discards the preview, and **Apply** commits the full-resolution adjustment as one edit.
- **Undo** and **Redo** are in **Edit**, **More Tools (…)**, and the image context menu. They step through rotations, crops, flips, and color adjustments on the current image. A rotation slider drag counts as one edit. Use **Ctrl+Z** and **Ctrl+Y** on Windows, or **⌘Z** and **⇧⌘Z** on Mac. Choose **Save Image** to write the current result. Opening another image starts a fresh history.
- Right-click an image and choose **Copy Image** for a full-size copy at its displayed angle, or **Copy Resized…** to choose a size. **⌘C** on Mac or **Ctrl+C** on Windows also copies the full-size image. **Save As…** exports PNG, JPEG, or WebP with the same resize choices. Both offer percentages and custom dimensions that preserve the aspect ratio.
- **Save Image** applies the displayed edits to supported single-image PNG, JPEG, and WebP originals after confirmation. **Print** opens the system print dialog for the displayed image.
- **Copy File to Folder…** and **Move to…** in the File and right-click menus let you select a favourite folder or browse for a destination. Both transfer the original file under its existing name and protect existing destination files. Copy keeps you in the source folder. Move keeps the image open in its new folder.
- **Duplicate** in either menu opens an independent copy beside the original, using names such as `Photo copy.jpg` and `Photo copy 2.jpg`. Unsaved edits carry over to the open copy.
- **Rename…** and **Move to Trash** are in the File and image right-click menus. Rename keeps the extension. Move to Trash advances in folder order, following the browsing loop setting. Click **Undo** in the notification or choose **Undo Move to Trash** in either menu to restore the most recently trashed image. Undo remains available during the session.
- **Image Properties** shows dimensions, format, file size, modification date, and available EXIF or color profile information. Reveal the source in Finder or Explorer from the same panel.
- **Save metadata** writes title, description, author, copyright, and comma-separated keywords as embedded XMP in JPEG, PNG, and WebP. It preserves the encoded image and unrelated metadata. Changes are applied atomically and stale edits are rejected. The Info panel explains when a file cannot be edited.
- **Edit in Bediz** sends supported originals to a Bediz build with file handoff support. Viewer-only formats and pixel edits open as a rendered PNG copy. With a rotated, supported original, choose **Open original** or **Open rendered PNG copy**. Installed older builds offer **Copy and open Bediz**, followed by Paste.
- With the image focused, **Shift+F10** opens its context menu. **Edit image** has keyboard focus. Press **→** to enter it, then **Enter** to choose an edit.
- **Slideshow** plays the current folder in order. Change the interval, loop, and transition while it plays. Escape ends the show. **Full Screen** hides the viewer controls and leaves the image context menu available. Use **← / →** to browse in full screen. Escape or F11 returns to the window.

Open **Settings** from the gear, or with **⌘+,** on macOS or **Ctrl+,** on Windows. **Interface → Appearance** offers **System** (the default), **Light**, and **Dark**. System follows the operating system as it changes. The choice applies immediately and is remembered across launches. **Interface** also switches among six layouts and controls the folder and properties panels. **Floating Controls** provides an icon-only dock. Click **…** to open a labelled **More Tools** menu directly above the button. Image Properties starts off by default. **Playback** sets folder and slideshow transitions independently, along with the slideshow interval and looping.

**Settings → Updates** shows the installed version and checks for newer releases. macOS checks GitHub Releases. Windows uses Microsoft Store update detection, which requires a Store-installed MSIX package.

## Formats

Seyir ships decoding for JPEG, PNG, WebP, GIF, TIFF, BMP, ICO, PNM, TGA, DDS, Radiance HDR, farbfeld, and SVG/SVGZ. It displays the first frame or page of animated and multi-page files. Native codecs can add HEIC/HEIF, AVIF, JPEG 2000, PSD composites, camera RAW, and other formats available on the system. Windows codec coverage can vary with installed image extensions. Unsupported files report an error in the viewer.

Decoding and indexing run off the UI thread. A bounded image cache and nearby-image loading keep browsing responsive. Folder thumbnails load as they scroll into view. Display textures for very large graphics may be downsampled to fit the GPU, while the full decoded image remains available for copying.

## Open With

- **macOS.** Open the DMG and drag Seyir into Applications. In Finder, right-click an image and choose **Open With → Seyir**.
- **Windows.** Setup installs Seyir for the current user and adds an Explorer **Open with** entry. If you use the portable ZIP, extract it and double-click **Register Open With.cmd** once. Run registration again if you move the portable app, and use **Remove Open With.cmd** before removing it. Registration preserves your current defaults.

## Build

Use Rust 1.93.1 or newer. Run `cargo run --locked` from this repository. Pass an image path after `--` to open it at launch.

| Platform | Native package |
| --- | --- |
| macOS 14 or later | Run `scripts/bundle-macos.sh` to build a locally signed app, DMG, and ZIP in `dist/`. |
| Windows x64 | Run `cargo build --locked --release` to produce `target/release/seyir.exe`. With Inno Setup 6 installed, run `packaging/windows/bundle-setup.ps1 -ExecutablePath target/release/seyir.exe` to build Setup. |

The **Native builds** GitHub Actions workflow runs tests on both platforms and uploads the macOS and Windows packages. GitHub requires sign-in to download workflow artifacts.

For a source check, run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked --all-targets`.
