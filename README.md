# Seyir

Seyir is a native image viewer for macOS and Windows. Open one image and use the arrow keys to browse its neighbors. **Show Folder Browser** opens the thumbnails and selects the image already on screen. In **Focus Mode** and **Floating Controls**, the browser starts hidden and opens from the folder icon on the floating toolbar. Drag the dotted grip or folder name to move the pane. Drag an edge or corner to resize it.

## What’s new in Seyir 3.5.0 (build 61)

- In **Edit Image → Resize Image…**, choose **By Percentage**, **By Dimensions** or **By File Size**. One live preview shows how the pixel dimensions and estimated file size change.
- In **Browse**, use **Back**, **Forward**, **Up** or the clickable folder path. Open **Locations** to jump to a connected drive or turn on **Show Hidden Folders**.
- Open **☰** or right-click a photo to find **Edit Image**, **Collage** and **Manage Images** in the same order. **Copy Image** stays one click away on the right-click menu. **Collage → Recent Projects** reopens saved projects.
- **Quick Jump** lets you scan a folder without opening every picture. Hover over the filename and photo count, then drag along the preview bar. Release to open the photo. In full screen, move to the lower left to reveal the count. Quick Grid shows the current date as you scroll through date groups.
- Choose **View → Fit Width** for long pages or **Fit Height** for panoramas. **F9** opens a borderless window. Move to the bottom edge for the usual toolbar, or to the top for a drag handle and exit button. **Esc** returns to your previous layout.
- Hold **K** over a photo or choose **View → Color Picker**. Click to copy a HEX value, or Shift-click to copy RGB.
- In **Edit Area → Select Area**, click with **Magic Wand** and adjust Tolerance to select a connected color. Use **Selection Brush** to paint, add, subtract or intersect. Adjust the brush size and feathering. Undo individual strokes while painting, then choose **Done** to keep them as one edit. Invert the selection, or expand or shrink its edges. Use **Adjust → Light & Color** to change exposure, brightness, contrast, warmth and saturation just inside the selection. Adjust opacity to blend the result.
- After applying areas, use **Edit Image → Saved Edit → Save Editable Version** to keep the latest group on this device. Open the same original at the same location and choose **Restore Editable Version** to edit those areas again. This saves one group per original, including inserts and the image before that group. The existing **Save Edited Version** keeps a separate flattened PNG. Each version has its own delete command.
- Open **Export Preview** in **Save As** or **Batch export** to see the encoded result, dimensions and file size. Click the preview to check detail at 1:1. Use the arrows to inspect other photos in a batch.
- **Copy for Sharing** puts the current image on the clipboard at up to 2,048 pixels on its longest side. To copy a local original into another app, drag its filename from the status bar or hold **Option** on Mac or **Alt** on Windows while dragging the photo. File dragging is unavailable for archives, clipboard images and photos with pending pixel edits or rotation.
- Hover over the icons in **What’s New** to see small demonstrations. The new tools are available in all 23 interface languages. The main toolbar is unchanged.

## What’s new in Seyir 3.4.1 (build 57)

- **Edit Area** gives the photo the space previously used by the fixed top controls. Open **Adjust** on the floating toolbar to choose an effect. Hover over Blur, Pixelate or Solid Fill to preview the result before clicking. **Select Area** holds the shapes and feathering. **Insert** holds photos, text, emoji, stickers, SVG, watermarks and the drawing pen.
- Drag the dotted grip to place the toolbar. Double-click the grip to follow the selection again. Close the small panel to see more of the photo. Select a thumbnail below to return to that area's settings. The bottom strip keeps Undo, Redo, Cancel and Apply together.
- In **Edit Area**, combine shapes with **New**, **Add**, **Subtract** and **Intersect**. Use the floating toolbar to preview adjustments and the selection tint to see which pixels will change. Undo and redo individual edits before applying the whole group.
- The interface, What’s New guide and offline emoji search now support Greek, Dutch, Swedish, Norwegian Bokmål, Finnish and English (GB). Choose your preference in **Settings → Interface → Language**.

## What’s new in Seyir 3.4.0 (build 54)

- **Edit Area** keeps the photo steady as you switch adjustments. The preview stays visible until Apply finishes, and the viewer restores your zoom and position for edits that keep the image dimensions.

- **Find a command** with **⌘K / Ctrl+K** or use the Help menu. Type a tool name such as Blur, choose a result with the arrow keys and press Enter. The list follows what you can do with the current image.
- In **Quick Grid → Group by date → Photo Stacks**, slide the pointer across the middle of a collapsed stack to preview the burst. Click the count to expand it. The star at the lower right sets the cover. The checkmark at the upper right still marks a Pick. Bulk actions on a collapsed stack affect only the cover.
- Press **H** for **Focus check**. Pink highlights indicate high-contrast edges on a reduced preview. Use them as a visual aid and check the original at actual pixels for fine details. Press H again to hide the overlay. Exports never include it.
- **File → Open → Recently viewed** shows a visual history. Seyir remembers folder sorting, thumbnail size, covers and grid grouping. Private browsing pauses folder memory and hides recent photos.
- **Edit Image → Re-edit Areas…** reopens the last applied group while its result is current. Correct a caption or move a logo, then Apply again. Undo restores the previous result. Switching photos, reloading the file or applying another pixel edit ends that editing session.
- In **Edit Area → Insert**, choose a file, drop a picture onto the canvas, or paste. **My Stickers → Save sticker** keeps a reusable transparent copy of the insert. Right-click a saved sticker to remove it. **Select Area → Feather** softens mask edges. Hold **Clean preview** to hide handles and guides. Hold Compare to see the original.
- **Save As → Export presets** remembers named size, format, target file size and metadata choices across launches. In **Batch export**, use **Watermark** to add a saved sticker or **Contact sheet** for A4-proportioned PNG pages with up to 20 thumbnails and optional file names. Existing files are skipped.
- In **Collage**, drop a photo on a frame to replace it. **Frame style** adds a border and soft shadow to selected photos in layouts other than Puzzle. **Watermark** places a sticker on the design. **Duplicate design…** takes a replacement set of the same size, retains captions and styling, and resets photo framing. Under **Custom**, saved layouts are available directly in **My templates**.
- Drag the titles of Resize, Copy Resized, Save As and Batch export to remember their positions separately. Double-click adjustment sliders to reset them. Recently chosen colors are shared between the drawing, text, fill and collage tools.

## What’s new in Seyir 3.3.2 (build 52)

- **What’s new** now walks you through real edits in your language. For example, try changing a shirt’s color while preserving the folds, or blur a face and pixelate a license plate in one pass. Find the guide in **Settings → Updates**.

- Choose **Edit → Edit Area…** or right-click an image and choose **Edit Image → Edit Area…**. Under **Adjust**, blur, pixelate, adjust shadows and highlights, replace a sampled color, convert to black and white, sharpen, fill, or use the Healing Brush for small spots.
- Open **Select Area** and choose **Rectangle**, **Ellipse** or **Polygon** to limit an effect or trim an insert. Click to add polygon points. Double-click, press Enter or click the first point to close the shape. Drag individual points to refine it. The strip above **Apply** shows a live thumbnail for each area. Select a thumbnail to return to that edit.
- Use **Select Area** or the floating toolbar to combine shapes within the active area. **New** replaces the selection, **Add** extends it, **Subtract** cuts holes, and **Intersect** keeps only the overlap. Choose a rectangle, ellipse, polygon or freehand outline. For example, add two ellipses to blur multiple faces together, or subtract a face from a background adjustment. Each completed shape is one undo step. **Add Area** still creates an independent edit with its own settings.
- The tint shows which parts of the photo will change. Toggle it with the eye on the floating toolbar. The toolbar follows the selection. Drag its dotted grip to reposition it. Hover over an adjustment to preview it, or use the controls on an insert to duplicate, reset or remove it. **Clean preview** hides the tint and controls. A selection with no overlap is empty. Use **Undo**, **Add** or **New** to recover it.
- On a touchscreen, hold one finger on the photo for about half a second, lift it, then tap **Edit Image → Edit Area…**. The active area keeps its outline and handles while you adjust a setting or move focus away. The guides stay out of the saved photo.
- Drag the round rotation handle to turn the selection and its contents together. **Item only** keeps the frame fixed while turning the insert. For adjustments, rotation moves the mask and leaves the photo upright. Hold Shift to snap to 15° increments or double-click the handle to reset the angle.
- With a mouse, trackpad or touchscreen, choose **Select Area → Draw** to trace a selection and release to close it. Choose **Insert → Draw** for a pen with color, brush size and stroke undo. Choose **Done** to turn the strokes into one movable, resizable insert.
- Under **Insert**, paste an image, add styled text, search 3,944 emoji, paste SVG code, or place a text or logo watermark. Use the **Category** and **Skin tone** icons in the emoji picker to narrow the results without leaving the picker. Adjust opacity or crop a pasted picture independently. Choose **Crop Image** to trim the final composition.
- Choose **Add Area** for each new effect. Use **Areas** to select, reorder, hide, duplicate, or remove entries. Drag corners to resize. Hold Alt or Option while moving to bypass snapping. Hold **Compare** to see the original. **Apply** combines all visible areas in one undo step. Individual areas remain editable until Apply.
- In **Edit Area**, use **Undo** and **Redo** beside the thumbnails or the usual shortcuts (Mac **⌘Z / ⇧⌘Z**, Windows **Ctrl+Z / Ctrl+Y**). Each drag, slider adjustment or brush stroke counts once. While drawing, undo individual points or strokes. After **Done**, undo the whole shape or drawing in one step. **Apply** keeps the batch together in the viewer’s history.
- While **Edit Area** is open, **⌘V / Ctrl+V** fits a clipboard image into the selected area, preserving proportions and transparency. In text and SVG fields the same shortcut pastes text.
- **File → Saved Edit** shows the commands that apply to the current photo. Save an edited copy, restore it later or delete the saved version without changing the original file.
- **File → Open → From Clipboard** opens a clipboard image in its own right with **⌘V / Ctrl+V**.

## What’s new in Seyir 3.3.1 (build 44)

- **File → Open** brings images, folders, ZIP archives, collage projects and recent images together. Use **⌘O / Ctrl+O** to go straight to the image picker.
- Choose **File → Collage** or right-click a photo and choose **Collage** to create a collage or reopen a project. The Picks panel and Quick Grid still have their selection shortcuts.
- **Folder tools** is now in the folder browser’s sort menu. Press **⌘F / Ctrl+F** to find a filename in the current folder.

## What’s new in Seyir 3.3.0 (build 43)

- Use **Alt + Left / Right** (Option on Mac) for browsing history. Lock zoom with **Z** to keep the same part of the next photo in view. Hold **Q** to see the whole image, or **M** over a photo in Compare to inspect the same detail on both sides. Smooth motion and an image-tinted background are optional in Settings.
- In **Quick Grid**, group by day, month or year. **Photo Stacks** collapses adjacent shots taken within two seconds of each other. Click a stack’s count to expand it. **Find similar photos** in Folder tools suggests matches for you to review.
- Create named **Collections** in Picks. Quit with Smart Review active and use **View → Resume Review** next time to return to your place.
- Draw a horizon in Crop to straighten a photo. Try film grain and light or dark vignettes in **Light & Color**. **Quick export…** reuses the last successful export settings in this session and asks where to save.
- Try **Fridge Magnets** in Collage. Star favourite layouts, save themes, copy a caption style and align text with guides or the arrow keys. Hold Shift for larger steps. Choose an output size for social posts, wallpaper or printing.
- After an interruption, **File → Recover collage** can restore a draft when the original photos or saved project are still available. Save a portable **.seyir** project to keep copies of the photos with your design.

## What’s new in Seyir 3.2.1 (build 42)

- Click a caption on a collage photo to reveal its handles. Drag the text to move it, a corner to resize it proportionally, or the circular arrow to rotate it.
- Use the nine-dot grid in **Frame text** to snap the caption back into alignment. Enter an exact size or angle for fine adjustments. **Save Collage Project…** keeps the caption editable in its new position.

## What’s new in Seyir 3.2.0 (build 41)

- The folder browser keeps **Favourites** inside **Browse**. Switch between **Folder Library** and **Folder Covers**, or expand the browser for **Split View**. **More Tools** now opens from the **☰** button at the far right of the toolbar.
- In **Quick Grid** (**G**), **⌘-click** on Mac or **Ctrl-click** on Windows to toggle photos. **Shift-click** selects a range. Drag a rectangle, use **Select** on touch screens, or press **⌘A / Ctrl+A** to select all visible results. **Esc** clears the selection first.
- The selection bar offers **Compare** for two photos, **Collage** for 2–64 photos, **Photo Wall** for 65–400 photos, and **Batch export…**, **Pick**, **Copy**, **Move**, **Rename** and **Move to Trash** for the group. Renaming previews the numbered names before you confirm. Archive members can be copied out. The archive stays read-only.
- In the folder browser, **Picks** brings together marked photos from different folders and archives. Browse, play a slideshow, or use Quick Grid to work on a subset. Offline photos keep their marks and reappear after reconnecting and refreshing.
- **File → Open → From Clipboard** (**⌘V / Ctrl+V**) opens a clipboard image for editing. It stays in memory until you save a copy. Changing images or quitting prompts you to save.
- **Batch export…** previews filters, Light & Color presets and your saved looks on the first image. Choose the strength, output size and format. Export reads saved originals and skips existing output files.
- In **Picks**, tick the photos you want to use, or use **⌘-click / Ctrl-click** and **Shift-click**. **Compare** appears for two photos. **Collage** opens up to nine Picks by default. For larger albums, **Quick Grid** starts with the first nine selected. Select up to 64 photos for a collage. All 23 templates adapt to the photo count. Use the arrows above the thumbnails in **Photo order** to browse ten at a time.
- For a larger collection, select 65–400 photos in **Quick Grid** and choose **Photo Wall**. You can also switch from **Collage** to **Photo Wall** in the editor heading before adding photos. Start with a regular grid, change the template or framing, then export at up to 6000 pixels on the long edge. A square wall with 400 photos uses 20 rows of 20. The **…** menu offers copying, batch export and **Remove from Picks**. Removing a Pick keeps the file on disk.
- Select one or more photos and open **Frame text** to add a caption or slogan (up to three lines and 96 characters). Choose an installed font, size, colours, placement and rotation. Try **Arch**, **Wave**, **Blow** or **Explode**. Text follows the photo and stays editable in the project. Fonts are referenced by name, so another computer may substitute a different font.
- In **Collage**, use **← / →** to cycle through all 23 templates. **Puzzle** cuts interlocking photo pieces. **Clothesline** hangs framed prints from curved ropes with wooden pegs. **Daisy** arranges photos around golden centres. Pair **Milky Way** with the **Space** theme for spiral arms, stars and planets. **Heart**, **Diamond**, **Circle** and **Hexagon** shape the entire collage. **Scattered Prints** tilts each framed photo, and **Photo Strips** groups photos in columns. Drag numbered thumbnails in **Photo order** to insert a photo in another position, or drag between photos on the canvas to swap. **Option / Alt + ← / →** moves the selected photos together.
- Choose **Custom** to design your own template. Set the frame count or adjust the columns and rows, then drag across neighbouring cells and choose **Merge**. Select a merged frame and choose **Split** to divide it again. **Save template** stores the layout in **My templates** without any photos. Use **Done** to go back to framing. Match the frame count to your photos to export the result.
- Use **⌘-click / Ctrl-click**, **Shift-click** or the checkmark in **Photo order** to select more photos. **Remove**, **Delete** or **Backspace** removes them from the collage and fits the remaining photos into the template. The source files and Picks stay intact. Select one photo and choose **Replace photo…** to change that slot. **Undo** restores the previous arrangement.
- Choose **Save Collage Project…** to keep editing later. A **.seyir** file includes full-resolution copies of the original photos with their metadata, plus photo order, framing, template, colors, title, filter and output settings. It can be as large as the originals combined. Choose **File → Open → Collage Project…** or **File → Collage → Open Collage Project…** to reopen it. You can also drop the file into Seyir. **⌘S / Ctrl+S** updates the open project. Add **Shift** to save a separate copy.
- Floating panels remember their placement. Gallery previews have rounded corners and use more detail on high-resolution screens within the existing memory limit.

## What’s new in Seyir 3.1.0 (build 38)

- Press **G** for Quick Grid and **P** to pick 2–9 photos. Choose **Create Collage…** in the grid or **File → Collage → Create Collage…**. With no Picks in the list, Seyir uses a multi-file selection or opens a photo chooser. It reads the saved photos, including images in ZIP and CBZ archives. Save any edits you want to include first.
- Browse all 12 templates in the strip below the collage. Use the arrows, scroll with the mouse or trackpad, or drag the strip. Click a layout to try it in the large preview. **All 12** opens an optional overview of your photos in every layout.
- Drag photos onto one another to swap them, or use **Shuffle photos**. Double-click a photo to zoom and reposition it. Press **Esc** to finish reframing. Each photo keeps its framing across layout changes. The collage has its own **Undo** and **Redo** buttons.
- Choose from eight themes and eight aspect ratios. **Spacing** controls the gaps between photos, **Margin** changes the outer border and **Corners** rounds the photos. Add an optional title or filter. Choose a long edge of 1200, 2400 (default) or 3600 pixels next to the format, then **Save As…** to write a new PNG or JPEG. Removing a photo from the layout leaves the original and its Pick intact.
- In **Edit Image → Light & Color…**, the sparkle button opens **More filters…** with Y2K Flash, 35mm, Dream Glow, Cinematic, Matte, Faded and Bold B&W. Adjust **Strength**, hold **Compare**, then **Apply** for one undoable edit. **Crop** also offers 4:5 and 9:16.
- Closing Light & Color, Crop or Resize with a pending edit offers **Apply**, **Discard** and **Keep editing**. Applying updates the working image. If you quit, you can then decide where to save it. For a changed collage, choose **Save Collage Project…** to keep the editable version before closing. Canceling the file chooser keeps the collage open.

## What’s new in Seyir 3.0

The standard 3.0 app uses your existing Seyir settings. It includes all the features introduced in these previews.

| First preview | Try this |
| --- | --- |
| 2.7 | Press **G** for Quick Grid. Use the size slider, filter, sort or move with the arrow keys. Enter opens the selection. Escape returns to the original view. |
| 2.7 | **R** starts Smart Review. **P** picks, **X** rejects, and both advance. Use **→** to skip, **←** to revisit, and **Backspace** to undo the last decision. Escape ends the review. Picks persist. Rejections last for the session and are available under **View → Show Rejected**. Neither modifies an image. |
| 2.7 | Hold **O** after an edit to see the original. **I** toggles image and camera information. See **View** for Always on Top and **File** for Copy File Path and Set as Desktop Wallpaper. The wallpaper confirmation shows the saved file. |
| 2.8 | **File → Saved Edit → Save Edited Version** keeps one full-resolution PNG of your edited image. Reopen the source and choose **Restore Edited Version** to load that result in one undo step. **Delete Saved Version** asks for confirmation and removes only that PNG. The submenu appears when at least one command applies. The saved version is tied to the original path and pixels. Renaming or changing the source can make it unavailable. |
| 2.8 | Use **Light & Color → … → My presets** to save, apply and remove named settings. In **Detail**, try Noise reduction and Restore faded photo. |
| 2.9 | Choose **Folder tools** from the folder browser’s sort menu to browse a collection or find exact duplicates. Include subfolders is optional. Select a duplicate group to browse it. Nothing is deleted. Open **View → Filter → Advanced search** for camera, year, minimum megapixels and file size. Right-click a favourite to move it to the top. |
| 3.0 | The new start screen offers image and folder shortcuts. Private browsing hides history and favourite shortcuts there. The grid loads visible thumbnails on two background workers. |
| 3.0 Preview 2 | Press **G** and **⌘F** to search filenames. Press **↓** to move from search to the results. Hold **Space** for a larger preview and press **P** or click the checkmark to toggle a Pick. |
| 3.0 Preview 2 | After an edit, press **Shift+O** and drag the divider. Double-click it to center it. The original follows zoom and pan when the dimensions match and the view is unrotated. Otherwise it fits the window. Press **Esc** to finish. |
| 3.0 Preview 2 | Image Properties shows the saved edit’s size, can reveal it in its folder, and offers the same commands as **File → Saved Edit**. |
| 3.0 Preview 3 | Open **About Seyir** from the Mac app menu or Settings. Click the version to copy the build details, or jump to What’s New and Keyboard Shortcuts. |
| 3.0 Preview 5 | Hover over a photo in the folder browser, contact sheet or filmstrip and hold **Space** for Quick Look. Move the pointer between images to preview more photos. Release Space to return to your current view with all edits intact. |

### Mac development previews

The 2.7 through 3.0 preview builds share a separate **Seyir Preview** profile. Finder keeps the installed viewer as the image handler. Launch a preview and drop files into its window. Save Image, Move and Trash still affect real files, so use copies when testing them.

To build a standalone local Mac preview, run `sh scripts/preview-macos.sh`. The app and ZIP appear under `dist/development/Mac Previews`. The script signs locally and leaves the installed app in place.

## Using Seyir

- The native menu bar groups commands under **File**, **Edit**, **View**, **Slideshow**, and **Help**. Press **F1** or choose **Help → Keyboard Shortcuts…** for the shortcut reference. On macOS, use the system menu bar. On Windows, press **Alt** or choose **More Tools → Show Menu Bar** to reveal it. Choose **View → Hide Menu Bar** to hide it again.
- Choose **File → Open** in the native menu bar or **More Tools → File → Open** in the viewer. Select **Image…**, **Folder…**, **ZIP…**, **Collage Project…**, **From Clipboard** or **Recent Images**. You can also drop an image into the window or open it from Finder or Explorer. The folder browser starts at your home folder and follows the parent of the image you open.
- Open **☰ More Tools** or right-click a photo for **Edit Image**, **Collage** and **Manage Images**. Choose **View** for zoom, **Fit Image** and **Actual Pixels**. Find saved versions under **Edit Image → Saved Edit** when available.
- Under **Collage**, choose **Create Collage…** to pick photos, **Create from Picks…** to use Picks in the current list, or **Create from Selection…** to use checked Picks or photos opened together. **Photo Wall** uses the same selection or asks for photos. Use **Open Collage Project…** or **Recent Projects** to continue a saved project. The native menu bar still offers **File → Collage**.
- **Browse** has its own Back and Forward history for folders visited in this window. Use **↑** to move up one level or click a folder in the path. On a narrow panel, **…** reveals earlier folders. Private browsing pauses folder history.
- Use **Locations** (the drive icon on narrow panels) to jump to Home, Desktop, Documents, Pictures, Downloads, external drives and mounted network shares. Reopen it to refresh the list. **Locations → Show Hidden Folders** toggles hidden directories and remembers your choice. **Open Folder…** opens the system picker.
- In **Browse**, click the star beside the current folder name to save it. **Favourites** appears above the folder contents once you save a folder. Click the heading to collapse it. Seyir remembers that choice across launches.
- Up to three favourites appear here, with pinned folders first. Use **…** on a folder to pin, unpin or remove it. **Undo** restores the last removed favourite. For a larger collection, choose **See all** to search and sort the full library, then **Done** to return. Filmstrip has a compact Favourites menu.
- Choose **Folder Covers** beside the Favourites heading for previews of up to three images per folder. Seyir remembers the view and pins across launches.
- Widen **Browse** with Favourites expanded to enter **Split View**. Choose a favourite on the left to preview its contents on the right. Click a thumbnail to open that photo, choose **Open folder** to browse the directory, or close the preview to return to the current folder. **Picks** keeps its own tab. Collapsing Favourites gives the grid the full width of the browser.
- Press **⌘F** on Mac or **Ctrl+F** on Windows to search image filenames in the current folder. Use ↑ / ↓ to choose a match and Enter to open it. The viewer’s arrows then browse the full folder. Reopening a folder or Favourite selects its last viewed image, including after relaunch. Seyir remembers the 256 most recently viewed folders.
- Select or drop several images to browse just those files in the order Seyir receives them. Choose **View → Filter** or open the folder browser’s sort menu to narrow the list by filename, extension (such as `.jpg`), orientation, or Picks. Click the × on the count above the image to return to the full folder. In folder view, Seyir checks for added and removed files in the background.
- Press **P** to pick a photo or remove its checkmark. Picks appear on thumbnails and stay on this device across launches. **File → Picks** and the image context menu offer **Show Picks Only** and **Copy Picks to…**. Choose a favourite or another destination to copy the saved originals with their metadata.
- **File → Open → Recent Images** remembers up to 12 opened images across launches. Choose **File → History → Clear Recent Images** to empty the list. **Private browsing** pauses updates to recent images and last-viewed folder positions for this window until you turn it off or close the window. Picks and Favourites still work.
- The window title shows the current filename. The status bar shows its position among the folder’s images. In full screen and Floating Controls, a temporary caption shows both. Move the pointer to the lower-left corner to see it again.
- **← / →** or the mouse’s side buttons browse in the selected order. With the Folder Browser’s file list visible, **↑** opens the previous image and **↓** opens the next. They follow the displayed order, skip subfolders and work inside ZIP and CBZ archives. **Home** and **End** jump to the first and last images.
- Arrows, swipes, and navigation buttons wrap from last to first and first to last. Turn off **Settings → Playback → Loop folder browsing** to stop at the ends. Slideshow looping has its own setting. The folder sidebar can sort by natural filename order, most recently modified, or **Date taken**. Date taken uses EXIF capture times, newest first. Images without a valid date come last.
- On a touchscreen, press and hold an image with one finger to open its context menu. Lift your finger, then tap a command. Swipe left or right at Fit zoom to browse the next or previous image. Double-tap a fitted photo to zoom in around your finger and double-tap again to return to Fit. Pinch to zoom around your fingers, then drag with one finger to pan a zoomed image.
- Press **C** or choose **View → Compare Side by Side** to pin the current image on the left. Browse and edit on the right. Zoom and pan in either pane to move both views together. **Swap sides** changes the layout. Hold **B** to see the pinned image in the active pane, then release to switch back. **Keep winner** pins the active photo and advances to another image. Press **C** or **Esc** to return to the active photo.
- Animated GIF, PNG and WebP images play automatically. Press **Space** to pause or resume. During a slideshow, Space controls the show. Editing works on the displayed frame. Use **Save As…** to export it as a still image.
- Hold **M** over a photo for a temporary 3× magnifier. Press **Z** or choose **View → Lock Zoom While Browsing** to keep your zoom level as you move between images. Each photo starts centered. Fit mode fits each new image to the window.
- Press **T** or choose **View → Show Filmstrip** to show the folder’s images beneath the canvas without switching layouts. Press T again to hide them. Floating Controls also offers this command under **More Tools**. The strip starts hidden and remembers your choice. In the dedicated Filmstrip layout, T controls the existing folder strip. Full screen and slideshow hide it temporarily.
- **Settings → Interface → Language** changes the main controls and menus immediately and remembers your choice. On first launch, Seyir uses a supported system language and falls back to English. The 23 options are English, English (GB), Arabic, Bulgarian, Simplified Chinese, Dutch, Finnish, French, German, Greek, Hebrew, Italian, Japanese, Korean, Norwegian Bokmål, Polish, Brazilian Portuguese, Russian, Spanish, Swedish, Thai, Turkish and Vietnamese. Some diagnostic messages and system dialogs may remain in English.
- **Settings → Interface → Thumbnail size** sets Small, Medium, or Large previews in the folder browser, Filmstrip, and Contact Sheet.
- Double-click to switch between **Fit** and **1:1** at the pointer. Hold the middle mouse button for a temporary close-up. Zoom from 10% to 1000% with the toolbar or scroll over the image. Drag to pan along any axis where the image extends beyond the viewing area. Each axis stays centered when it fits. Click **Rotate** to turn the image 90° clockwise. Right-click the image and choose **Edit Image** for Crop, Resize Image, Light & Color, flips, and Edit in Bediz. Its **Rotation** section groups quarter turns with the fine-angle and reset controls.
- **Edit Image → Crop…** offers Free, Original, Square, 4:3, 16:9, 4:5 and 9:16 framing. Drag a corner to resize the crop or drag inside to reposition it. Use **Straighten** with the grid to level the image. Turn on **Trim empty corners** to keep the crop inside the rotated image. **Apply Crop** commits the rotation and crop together.
- **Edit Image → Resize Image…** shows one live preview with the original dimensions, file size on disk, new dimensions and estimated change in KB or MB. **Apply Resize** makes one undoable edit. Your original stays on disk until you choose to save.
  - **By Percentage** scales width and height together from 1% to 200%. At 50%, each side is half as long and the picture has a quarter as many pixels.
  - **By Dimensions** lets you enter a width or height in pixels. The other dimension follows automatically to keep the same proportions.
  - **By File Size** finds a proportional size under your KB or MB limit without enlarging the image. For the measured result, use **Save As…** at the new image’s full size, in the format shown (JPEG, PNG or WebP), with metadata removed. Other source formats use PNG for the estimate. Keeping metadata, changing formats or editing further can change the file size.
- **Edit Image → Light & Color…** opens a draggable palette with a live preview. Scroll sideways or use the arrows to choose Natural, Vivid, Warm, Cool, Mono, Portrait, Landscape, Golden Hour, Vintage or Dramatic. **Auto Enhance** also adapts to shadows, highlights, muted colours and colour casts. **Auto Greyscale** converts the image to monochrome and adjusts the tones.
- **Strength** scales a preset from the original at 0% to full effect at 100%. Editing a slider makes the current mix the new 100% setting. A preset opens the tab with its strongest adjustment. A dot marks each tab with a nonzero slider. Fine scale marks appear while you drag a slider and disappear when you release it. Double-click a slider to reset it, or click it and use the mouse wheel for fine adjustments.
- **Light** adjusts exposure (up to two stops in either direction), brightness, contrast, shadows, highlights, whites and blacks. **Color** adjusts warmth, tint, saturation and vibrance. **Detail** controls clarity, dehaze, vignette, sharpness and noise reduction. Use **…** to copy, paste or save adjustments. The histogram button in the header opens an RGB histogram sampled from the preview. It starts collapsed.
- Hold **Compare** to see the image as it was when the palette opened. Use the split button or **Shift+O** to drag a divider while adjusting sliders. **Esc** exits split view first. **Reset** clears all 16 adjustments. **Esc** or **×** asks what to do with pending adjustments. **Apply** commits the full-resolution result as one undoable edit.
- **Undo** and **Redo** are in **Edit**, **More Tools**, and the image context menu. They step through rotations, crops, flips, and color adjustments on the current image. A rotation slider drag counts as one edit. **Edit → Revert to Original** restores the loaded image and clears rotation in one undoable step. It leaves metadata and the file on disk alone. Use **Ctrl+Z** and **Ctrl+Y** on Windows, or **⌘Z** and **⇧⌘Z** on Mac. Choose **Save Image** to write the current result. Before you leave an edited image, Seyir prompts you to save, discard, or cancel. **Save As…** writes a separate copy. Opening another image starts a fresh history.
- Right-click an image and choose **Copy Image** for a full-size copy at its displayed angle, or **Manage Images → Copy Resized…** to choose a size. **⌘C** on Mac or **Ctrl+C** on Windows also copies the full-size image. **Save As…** exports PNG, JPEG, or WebP with the same resize choices. Both offer percentages and custom dimensions that preserve the aspect ratio.
- In **Save As…**, choose **Email** (1280 pixels) or **Social media** (2048 pixels) to limit the long edge without enlarging smaller photos. **Sharing → Target size** adjusts JPEG quality and, if needed, reduces dimensions to stay within the chosen limit. Exports remove embedded personal metadata by default. Turn off **Remove personal metadata** to keep supported EXIF and XMP from compatible JPEG, PNG and WebP originals.
- Choose **File → Batch export…** to export the Picks in the current list. If that list has no Picks, Seyir uses the active selection or filtered results. Review the count, choose JPEG, PNG or WebP, then select a destination. Batch export uses the saved files on disk, skips existing filenames and allows cancellation between photos.
- **Save Image** applies the displayed edits to supported single-image PNG, JPEG, and WebP originals after confirmation. **Print** opens the system print dialog for the displayed image.
- **Copy File to Folder…** and **Move to…** in **Manage Images** let you select a favourite folder or browse for a destination. Both transfer the original file under its existing name and protect existing destination files. Copy keeps you in the source folder. Move keeps the image open in its new folder.
- **Manage Images → Duplicate** opens an independent copy beside the original, using names such as `Photo copy.jpg` and `Photo copy 2.jpg`. Unsaved edits carry over to the open copy.
- **Manage Images** also includes **Rename…** and **Move to Trash**. Rename keeps the extension. Move to Trash advances in folder order, following the browsing loop setting. Click **Undo** in the notification or choose **Manage Images → Undo Move to Trash** to restore the most recently trashed image. Undo remains available during the session.
- **Image Properties** shows dimensions, format, file size, modification date, and available EXIF or color profile information. Reveal the source in Finder or Explorer from the same panel.
- **Save metadata** writes title, description, author, copyright, and comma-separated keywords as embedded XMP in JPEG, PNG, and WebP. It preserves the encoded image and unrelated metadata. Changes are applied atomically and stale edits are rejected. The Info panel explains when a file cannot be edited.
- **Edit in Bediz** sends supported originals to a Bediz build with file handoff support. Viewer-only formats and pixel edits open as a rendered PNG copy. With a rotated, supported original, choose **Open original** or **Open rendered PNG copy**. Installed older builds offer **Copy and open Bediz**, followed by Paste.
- With the image focused, **Shift+F10** opens its context menu. **Edit Image** has keyboard focus. Press **→** to enter it, then **Enter** to choose an edit.
- **Slideshow** plays the current folder in order by default. Turn on **Shuffle** to start from the current image and visit each photo once per pass. Previous retraces the shuffled order. Set the default in **Settings → Playback**, or change shuffle, interval, loop, and transition during playback. Escape ends the show. **Full Screen** hides the viewer controls and leaves the image context menu available. Use **← / →** to browse in full screen. Escape or F11 returns to the window.

Open **Settings** from **More Tools**, or with **⌘+,** on macOS or **Ctrl+,** on Windows. **Interface → Appearance** offers **System** (the default), **Light**, and **Dark**. System follows the operating system as it changes. The choice applies immediately and is remembered across launches. **Interface** also switches among six layouts and controls the folder and properties panels. **Floating Controls** provides an icon-only dock. Open **More Tools** with the **☰** button at the right end of the toolbar or floating dock. In **Tool Rail**, look just below the Seyir logo. Hover over the button for a short tip. Image Properties starts off by default. **Playback** sets folder and slideshow transitions independently, along with the slideshow interval and looping.

After an update, the start screen shows **What’s new** once in your selected language. Opening a photo directly leaves the card for your next visit to the start screen. You can close it with × or revisit the highlights in **Settings → Updates**. Select **Choose from 23 languages** to go to the language picker.

**Settings → Updates** shows the installed version and checks for newer releases. macOS checks GitHub Releases. Windows uses Microsoft Store update detection, which requires a Store-installed MSIX package.

The Microsoft Store edition has a **Rate Seyir** link in **Settings → Updates**. After one week a dismissible link also appears in Interface settings. It never opens a review window automatically.

## Formats

Seyir includes decoders for JPEG (including JPE, JIF and JFI), PNG, WebP, GIF, TIFF, BMP, ICO, PNM, TGA, DDS, Radiance HDR, farbfeld, OpenEXR, QOI and SVG/SVGZ. It displays the first view of MPO photos and plays animated GIF, PNG (APNG) and WebP images.

Seyir also opens the merged preview saved in **Photoshop PSD and PSB** files with 8-bit or 16-bit RGB or grayscale channels. It leaves the layers intact. Use **Save As…** to save a separate image. Portable FloatMap (PFM) and OpenEXR display as 8-bit previews.

HEIC/HEIF (including HIF), AVIF, JPEG XL, JPEG 2000 and camera RAW support depends on system codecs. Folder browsing recognizes additional RAW extensions including NRW, PEF, SRW, RWL, 3FR, IIQ, MOS, X3F, CRW and ERF. Actual support varies with camera model and installed codecs.

### Browse an image archive

Choose **File → Open → ZIP…** or drop a ZIP or CBZ onto Seyir. Images from nested folders appear together in a single list. Use the arrows, Quick Grid, Compare or the slideshow as you would in a normal folder. Seyir loads images on demand without extracting files to disk. The archive is read-only. Use **Save As…** to keep edits as a separate image.

Open one archive at a time. Seyir reads stored and Deflate-compressed images in archives up to 4 GiB and 50,000 entries. It skips encrypted entries, links, nested archives and images larger than 256 MiB.

### Viewing large images

Decoding and indexing run off the UI thread. A bounded image cache and nearby-image loading keep browsing responsive. Folder thumbnails load as they scroll into view. Seyir requests scaled previews from native Windows and macOS codecs, with a fallback for unsupported formats. For large photos, Seyir loads a scaled preview onto the GPU and draws full-resolution tiles over the visible area as you zoom in. The decoded image stays available for editing and copying.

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

## Emoji credits

Seyir bundles [Twemoji 17.0.3](https://github.com/jdecked/twemoji/tree/v17.0.3), artwork by Twitter and other contributors under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The SVGs are compressed for distribution and rendered at the chosen size. Emoji names and search terms use [Unicode Emoji 17](https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt) and [CLDR 48](https://cldr.unicode.org/). See the [Unicode license](assets/emoji/Unicode-LICENSE.txt), [graphics license](assets/emoji/LICENSE-GRAPHICS) and [catalog builder](scripts/emoji_catalog.py).
