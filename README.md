# Seyir

Seyir is a native image viewer for macOS and Windows. Open one image and use the arrow keys to browse its neighbors. **Show Folder Browser** opens the thumbnails and selects the image already on screen. In **Focus Mode** and **Floating Controls**, the browser starts hidden and opens from the folder icon on the floating toolbar. Drag the dotted grip or folder name to move the pane. Drag an edge or corner to resize it.

Right-click a photo or open **☰ More Tools** and choose **Edit → Adjust…**. Select **Full Image** or **Selected Area**, then choose a tool. Both targets offer color, detail and retouching tools. Choose **Selected Area** for additional tools such as Solid Fill, Make Transparent and Clone Stamp.

The subtitle under **Light & Color** or **Add adjustment** shows which target you’re editing. To switch targets, open **Adjust** again. Each target keeps its own settings.

In **Light & Color**, expand the **RGB histogram** for three optional tools. Drag the black, grey and white handles in **Levels** to set the endpoints and midtones. In **Curves**, click to add a point, drag to move it or double-click to remove it. For a flat photo, try increasing **Equalize** a little. It measures brightness within your target, including feathered edges. Under **Color → Channel Mixer**, choose a red, green or blue output or switch to **Monochrome**, then adjust how much each original channel contributes.

The **Adjust** panel opens near its button and looks for space clear of your selection. With **Healing Brush**, the panel opens below the button or flips above it when space is tight. Drag the panel by its title or dotted grip to see the part underneath. Double-click the title or grip to restore automatic placement.

### Save and reopen an editable photo

1. Make changes in **Adjust Image**. Click **Apply** at the top of the tool panel or at the bottom right of the window. The **Applied adjustments** panel stays open after **Apply**, whether pinned or floating. Click a numbered step to reopen its settings on the original photo.
2. Choose **File → Save Edit Project…** and give the file a name such as `Portrait.seyir`. The picker starts in **Pictures/Seyir Edits**. Change that location in **Settings → Interface → Default edit folder**, or choose another folder for this save.
3. Use **File → Open → Edit Project** to reopen the file. The project includes the source pixels, inserted pictures, selections and adjustment settings. You can move it to another computer without the original photo.
4. The panel appears when there are adjustments to show. It lists the full image first, then each selected area and any final crop. Hidden or disabled effects show **Off**. Click **×** to close the panel without changing the photo. Use **View → Applied adjustments** or right-click the photo and choose **Applied adjustments** to show or hide it. In a narrow editor window you can also open the list from the bottom strip.
5. Use **Add adjustment** under an area to combine effects. Click a numbered effect to edit its settings, or use its eye to turn it off and back on. Drag an effect up or down within the same area to change the order. Effects run from top to bottom. You can also select an effect for **Up**, **Down** and **Delete**, or right-click or long-press it. Use **Undo** or **Redo** to review a change.
6. Saving a project locks each selection’s position and shape. You can keep adjusting its effects. Click the padlock beside the area name to move or reshape it. Saving locks it again.
7. Click **Apply** and save the project again to keep your changes. Use **File → Save As…** to export the finished picture for sharing.

**Privacy** — Anyone with the project can see pixels you covered, blurred or cropped out. Share the exported picture when you want those details to stay private.

A project can preserve adjustments and transformations in order. Open **Edit → Edit History → Project steps** to revisit an adjustment or remove a step. Seyir renders the following steps again from the stored source.

**Saved Edit → Save Editable Version** uses the same `.seyir` format for a copy linked to the original photo on this device. Open that photo and choose **Restore Editable Version**. While you work on that version, the command changes to **Re-edit Adjustments…** and opens your latest applied steps. **Apply** updates the working image. Choose **Save Editable Version** again to keep changes, including deletions, the next time you open the photo. Older `.areas` versions are still readable and convert to `.seyir` when you save them.

## What’s new in Seyir 5.0.0 (build 112)

- **Slideshow** keeps the photo at a steady size. Click, tap, press a key or move the pointer near the bottom to reveal the floating controls. They hide after three seconds and stay visible while paused. Press **Space** to pause or resume. The gear opens playback and appearance settings for the current show.
- **Help → Feature Guide** opens the [illustrated guide](https://seyir.gokcol.online/features.html) in your browser while your photo and edits stay open in Seyir.
- **Edit → Adjust…** opens the same workspace from the photo’s right-click menu and the hamburger menu. Choose **Full Image** or **Selected Area** there. **Light & Color…** remains a direct shortcut.
- **Project steps** let you revisit adjustments alongside crops, rotations and resizes after reopening a `.seyir` project.
- **Animation** lets you step through frames and export a range as individual images.
- **Quick Grid** can group bursts, RAW and JPEG pairs, and edited copies. Contact sheets can also be exported as multipage PDFs with a header and footer.
- **Multi-crop** — Finish a selection in **Edit → Crop…** and choose **Add Crop**. Keep all the cutouts in one image with transparent gaps, or save separate numbered PNGs.
- **Touch and pen** — On Macs with a touch display running macOS 27 or later, Seyir now handles finger taps directly. Buttons stay in place between rapid taps and tolerate small movements. You can still drag a crop or pinch to zoom in the viewer.

- **Crop shapes** — Choose Rectangle, Ellipse, Polygon or Lasso in **Edit → Crop…**. The checkerboard shows transparent areas. When you use a non-rectangular shape, a hint above **Apply Crop** or **Save Crops…** shows which formats keep transparency.

- **Help and updates** — Press **F1** for tutorials and shortcuts. Open **About Seyir** to copy the version and build, read **What’s New** offline or check for updates. Daily checks are optional.

- **Browse** — Returning to a photo can reuse its display texture after checking that the file is unchanged. When memory runs low Seyir releases older decoded photos first. While dragging a slider, the preview can skip outdated work between layers. Apply still renders every visible adjustment at full resolution.
- **Adjust Image** — The floating tools make room for the detached **Applied adjustments** panel and your selection when space allows. Drag a panel to choose a position and double-click its grip to return to automatic placement.
- **Recover edits** — After an unexpected exit, reopen the same saved `.seyir` project and choose **Recover edits**. You can undo a recovered group of adjustments to compare it with the saved project. **Discard** removes the draft. **×** continues with the saved project and leaves the draft on disk. Private browsing skips recovery.
- **Tool groups** — The number beside a group shows how many tools are available for the current target. Hover over a closed group to see the list or tap to expand it. Target switches use a subtle transition when motion is enabled.
- **Find a command…** — Open search from the start screen or press **⌘K** on Mac or **Ctrl+K** on Windows. Try **Curves** to find the RGB histogram inside Light & Color, **file size** for Resize Image, or **EXIF** to open Metadata & Privacy. Results show available commands and shortcuts. Use ↑ and ↓ to choose a command and Enter to open it.

Seyir opens older editable projects. Projects that store a sequence of edits require build 110 or later. Save a new copy if you also need to use the project in an older build.

## What’s new in Seyir 4.8.0 (build 104)

**Adjust Image** keeps Light & Color, Blur, Pixelate and Sharpen at the top. Expand a group to see more tools for the current target.

- **Light & Color** — Use **Selective Color** to adjust hue, saturation and lightness in eight color ranges. With **White Balance**, click a neutral grey or white part of the photo. In **Color Grading**, drag the three wheels to tint shadows, midtones and highlights. Double-click a wheel to reset it.
- **Detail** — Clean up isolated specks with **Dust & Scratches**, soften warm skin tones with **Skin Smoothing** or reduce noise across a larger area.
- **Color Effects** — Choose shadow and highlight colors for **Duotone** or invert the colors with **Negative**.
- **Blur & Privacy** — Set the direction and strength of **Motion Blur**.
- **Retouch** — Paint light or shade with **Dodge & Burn**. Switch to **Move Area** to reposition a painted selection. For **Red-eye Correction**, select the pupils first to protect other red objects.
- **Creative** — Choose a selection to see Color Pop, Spotlight and Solid Fill.

Expand **Range mask** in a compatible adjustment to limit its effect by color, brightness or both. For example, select a sky, pick its blue, then adjust **Tolerance** to protect clouds. Each mask uses the image as it looks immediately before that step.

Click **+** (**Add adjustment**) to use the same effect again with different settings. In **Applied adjustments**, use **Copy adjustment stack**, then **Paste adjustment stack** on another compatible area, even on a different layer. The pasted adjustments follow existing ones and keep the destination shape and feathering. Undo removes the entire paste in one step. Brushes, Clone Stamp and inserted objects keep their own placement.

Choose **Layers → Layer options → Blend mode** to try Multiply, Screen, Overlay, Soft Light or Difference. Normal is the default. The layer opacity slider controls the combined result. Projects that use the new tools, masks, repeated adjustments or blend modes need Seyir 4.8 or later to reopen.

## What’s new in Seyir 4.7.0 (build 103)

- **Adjust Image** starts with one layer for your areas and inserted objects. **Full Image** adjustments always run first. Each area and object keeps its own settings.
- Click **Add Layer** at the top of **Adjust Image** or in the **Applied adjustments** panel on the right. This starts a layer with a fresh selection. Use **Layers** to see the controls. To add another area to the same layer, select an item in it and click **Add Area**.
- After you add a layer, **Adjust Image** looks for room to show complete rows of effects. In short windows, the panel reduces spacing while keeping the buttons full size.
- To combine effects on one selection, choose an effect such as **Blur**, then click **+** (**Add adjustment**) in its settings and choose **Black & White**. Both effects follow the selection when you move it.
- Drag an area or object heading onto another layer, or choose **Move to Layer** and select a destination. Moving keeps the item’s position, mask and effects. Moving the last item out removes the empty layer.
- Use the eye to hide a layer or the slider to fade all its items together. The padlock protects positions and layer membership. Choose **Move Layer**, drag on the photo, then click **Done** or press **Esc**. For a reopened project, choose **Layer options → Unlock positions** first.
- **Layer options** also lets you rename, reorder or delete a layer. Seyir applies layers from top to bottom, so later layers can cover earlier ones. Use **Undo** or **Redo** to revisit changes.
- Save as a `.seyir` project to keep layers editable. Earlier projects open as a single layer. Projects with custom layers require Seyir 4.7 or later. Export a JPEG or PNG to share the finished image.

## What’s new in Seyir 4.6.0 (build 100)

- In **Adjust Image**, right-click or long-press where selections overlap. Hover over an entry in **Overlapping areas** to trace its outline, then select it. Hidden areas stay out of the list. Selecting a locked area keeps its position locked.
- **Healing Brush** keeps the selection outline visible and respects edges and cutouts. Choose **Move Area**, close the brush panel or press **Esc** to reposition the selection with its strokes. Choose **Paint** to resume healing. When you return to an unlocked area from **Applied adjustments**, you can drag it straight away.
- In **Collage → Background**, choose a solid color, a two-color gradient or a blurred photo. Try a swatch sampled from the photos, or choose **Use selected photo** to change the blur source. The background follows that frame if you rearrange the photos.
- Set **Corners** for rectangular frames. In **Frame style**, adjust shadow strength and softness, then use **Apply to all** for matching borders and shadows.
- Open **Saved designs**, enter a name and choose **Save design**. Start a new collage with the design or apply it to an existing set that fits. Empty frames remember their framing for photos added later. Designs save the layout, canvas, background, spacing, borders, shadows and framing locally. Photos, captions and watermarks stay in your project.
- Undo shares unchanged selections between steps. Background workers start when first needed, and switching folders in Collage cancels outdated scans.

## What’s new in Seyir 4.5.0 (build 97)

- In **Applied adjustments**, click the eye on a step or a whole group to switch it off or on. Hold the eye for a temporary comparison. Hover over an area to see its outline. Visibility is saved in editable projects.
- **Undo and Redo** keep more steps on large photos and preserve your view when the image geometry stays the same. Light & Color and Sharpen refine detail after you pause.
- **Export Preview → Metadata & Privacy** shows the proposed filename and checks the encoded copy for location, camera details, personal fields and thumbnails. A question mark means the check was inconclusive. Use **Remove personal metadata** for sensitive photos.
- RGB color profiles are converted to sRGB during raster decoding. Floating-point HDR and OpenEXR images use a display brightness curve.
- Saved versions follow renames and moves made in Seyir. Picks and collections update across windows. The folder browser groups recent-file updates during rapid navigation.
- Drop multiple photos on a filled collage frame to fill free slots. Drop one photo to replace that frame. When a draft has missing photos, choose their new folder, retry after reconnecting the drive, or discard the draft.
- Additional fixes cover removable drives, accented macOS filenames, opening a group of photos from Explorer, interrupted edits, thumbnail decoding and right-to-left labels.

## What’s new in Seyir 4.4.1 (build 96)

- **Replace Original** keeps color added to greyscale JPEGs and PNGs, including text and pasted images. Transparent PNGs keep their alpha channel.
- When saving edited pixels, Seyir removes old EXIF and XMP thumbnails that could show cropped or covered areas. It also omits opaque camera maker notes that may contain previews. For sensitive photos, choose **Save As… → Sharing → Remove personal metadata**. Re-export older copies if they might contain an original preview.
- Checked photos stay selected when an earlier file goes to Trash. Opening another group of files clears the old checks. **Picks → Show in Grid** now selects only visible matches after a search or grouping change.
- The Windows x64 installer and portable ZIP include the Visual C++ runtime in the application.

## What’s new in Seyir 4.4.0 (build 95)

- **Adjust Image** has two rows at the bottom. Select **Full Image** or an area in the upper row. Use **Add Area** to create a selection, or open **Areas** to switch between selections, duplicate one or remove it. When space is tight, the thumbnails scroll while **Cancel** and **Apply** stay at the bottom right.
- **Re-edit Adjustments…** now keeps deleted steps out of the list after **Apply** when you return to a restored edit. Choose **Save Editable Version** before leaving the photo to keep the changes in a local `.seyir` project.
- **Light & Color** shows **Saturation −100** first in its summary when that setting removes all color from the photo.
- **Applied adjustments** stays open after **Apply**. Click any step to edit it again. Close the panel with **×** and bring it back from **View** or by right-clicking the photo. The panel hides when there are no adjustments.
- Drag the panel header to move it over the photo. Click the pin to return it to the right side.
- In **Applied adjustments**, a soft blue group shows changes to the full image. Each selected area has an amber group with its name, shape and lock. A check mark identifies the selected step. **Replace Color** shows both colors and the tolerance. Hover over a step to read its full summary.
- Right-click or long-press an adjustment to change its order or remove it within its group. Saved areas open locked so you can change the effects without moving the selection.
- Opening a single project at startup works even when macOS sends the same file twice. Open one project at a time, separately from ordinary photos.
- Save a portable **.seyir** edit project and reopen it to revisit any step in **Applied adjustments**. **Apply** is also available in the floating panel’s header.
- Fine-tune the whole photo or a selection with **Levels**, **Curves**, **Equalize** and **Channel Mixer** in Light & Color.
- Open **Edit Image → Adjust Image** to work on **Full Image** or **Selected Area**. The **Light & Color** shortcut opens the same workspace directly. The main toolbar and floating toolbar keep their familiar controls.
- Try **Warm** on the full photo, switch to **Selected Area**, then move or reshape the selection and raise **Shadows**. Switching back keeps both sets of settings. Full Image adjustments run first, followed by the individual areas in order.
- Both targets have the same 17 Light, Color and Detail sliders, presets, filters, strength control and saved looks. **Auto Enhance**, **Auto Greyscale**, the histogram and clipping warnings follow the selection. Hold **Compare** to see the original, use **Shift+O** for a split view or press **M** for the 100–800% magnifier.
- Use **Undo** and **Redo** as you work. **Apply** groups the changes into one undoable edit in the viewer. A saved editable version keeps your full-image settings, selections and preset strengths together.

## What’s new in Seyir 4.3.0 (build 87)

- Inspect fine detail at 100%–800% in **Light & Color** or **View → Magnifier**. Drag a corner to resize the lens, scroll or pinch to zoom and turn on the optional pixel grid at 800%.
- In **Quick Grid → Group by date**, choose Day, Month or Year. Click a date heading or choose **Jump to date** to browse years and months with photo counts. **Missing capture date → Select** gathers undated photos for batch editing. Online-only files stay separate.
- In **Filter**, set your criteria and choose **Save filter…**. Choose a name under **Saved filters** to run those rules in another folder. The results reflect that folder’s current contents.
- In **Metadata & Privacy → Edit Metadata**, use **Copy Metadata** and **Paste Metadata** to transfer just the fields you choose. Save frequently used fields under **My templates**. The calendar lets you set a date and time together. When editing a batch, **Fill missing fields only** preserves existing values. You can add, replace or remove keywords and reuse recent ones. Check the Before and After values before saving.
- Choose **Edit Image → Copy edits**, then **Paste edits** on another photo. Preview any combination of Light & Color, filters, crop, rotation and flips, perspective and resize. Seyir remembers your choices after Apply. Undo removes the entire paste in one step.
- In **Light & Color**, hover over a slider label for a small example using your photo. **Show clipping** highlights pure black in blue and pure white in red. The percentages refer to visible preview pixels. These guides disappear when you turn them off and never appear in exports.
- Press **Z** to lock zoom. In **Settings → Playback → Folder navigation**, turn off **Keep zoom and position** if you prefer to center each new photo at the same magnification.
- When another app saves the open local photo, Seyir keeps the current view visible until it can read the replacement. If you have outstanding edits, choose **Keep editing** or **Reload**. Keep editing lets you save your work as a separate copy.
- Quick Grid reuses date groups as you browse large folders. Seyir checks visible thumbnails in small batches, refreshes changed previews individually and reuses image data between slider adjustments.

## What’s new in Seyir 4.2.0 (build 85)

The main toolbar is unchanged. The new tools are available alongside existing commands, through the right-click menu and command search.

- In **Image Properties**, turn on **Show missing fields** to see common fields grouped by image, camera and lens, capture settings and descriptive metadata. A dash means Seyir found no value for that field. A scan may have a digitization date and print resolution even when the original camera settings are missing.
- Open **Image Properties → Metadata & Privacy → Edit Metadata**. **Simple** opens first with title, date taken, description and keywords. **Basic** adds rating, credits, comments, city and country. **Advanced** groups all 28 editable fields, including camera settings, coordinates, digitization date, print resolution and orientation. You can switch views without losing your changes.
- **Metadata & Privacy** shows the **Before** and **After** values for each photo before writing. Switch between photos in a batch, turn on **Changes only** to focus on the differences, or go back to revise the settings. **Shift capture time** moves each existing timestamp earlier or later by the same interval. For example, choose **Earlier** and **2 hours** if your camera clock was two hours fast. Photos without capture times are skipped. Review the preview before choosing copies or updating originals.
- **Filter** searches embedded keywords. Separate terms with commas to match all of them. **Photos with GPS data** finds geotagged shots without displaying coordinates. Keyword and GPS searches use local files.
- **Available offline only** hides cloud placeholders. Arrow navigation and slideshows skip them. Open one directly to request it from your cloud provider. Seyir shows a percentage when available.
- **Smart Review** summarises Picks, Rejects and Undecided photos when you reach the end. Choose **Review remaining** to revisit skipped photos in order or **Compare remaining** to see them side by side.
- **Edit Area** lets you double-click a selection to enlarge it and double-click again to return. Use the wheel, pinch or **+** and **−** to zoom. Hold **Space** while dragging to pan, or use the middle mouse button. Press **0** to fit.
- **Light & Color** can flag clipped shadows in blue and highlights in red. Use the **1:1** loupe to inspect full-resolution detail and double-click an adjustment label to reset that control.
- **Edit Image → Perspective** straightens a photographed page or building. Drag the four corners, check the preview and choose **Apply**. **Edit History** lets you jump to an earlier or later step in the current image’s undo history. A new edit replaces the redo steps.
- In **Settings → Playback**, personalise the slideshow with a background colour or blurred photo, file names, capture dates and gentle pan and zoom. To change only the current show, open **Appearance** while it plays.

## What’s new in Seyir 4.1.0 (build 82)

- In **Edit Area**, hover over New, Add, Subtract or Intersect to see which parts of the selection will remain. Clone Stamp and Healing Brush also have illustrated tips. Floating panels share the same light and dark styling, and longer labels have more room in small windows.
- Large color adjustments and resizes use less working memory. Seyir reuses decoded photos to make thumbnails and checks recent files in the background, including when a drive is disconnected.
- If Seyir stops unexpectedly, reopen the same photo and choose **Recover edits** to resume the last completed draft. **Discard** deletes that draft. **×** dismisses the prompt for this visit. Drafts are written locally after two seconds of inactivity and are disabled in private browsing. Use **Save Editable Version** for work you want to keep.

### Cloud folders

Open **Browse → Locations** to see **Cloud drives**. The list refreshes when you open the menu and stays hidden when there are no detected cloud folders. On macOS, Seyir looks for iCloud Drive and file provider folders such as OneDrive, Google Drive and Dropbox. On Windows it looks for registered sync folders, common OneDrive, iCloud Drive and Dropbox locations, and mounted Google Drive volumes. You can also use **Open Folder…** and star a folder for quick access.

A small cloud in the thumbnail means the system reports the photo as online only. Open the photo to request a download. Seyir skips these files when building thumbnails, preparing neighboring photos and picking a folder preview. Your provider handles sign-in and sync. Saving changes inside a synced folder may sync them to other devices. For offline use, make the folder available offline through your cloud provider first.

## What’s new in Seyir 4.0.1 (build 80)

- Use **×** to close a dialog. **Esc** dismisses the active tool or dialog first. If a preview has pending edits, choose **Keep editing** to return to it. Settings take effect immediately and **Done** closes the panel.
- **Metadata & Privacy** protects your draft when you close the main window. **Preview changes** lets you review the result before saving a copy or confirming an update to the original.
- In **Edit Area**, hold **Clean preview** to hide the guides and **Hold to compare** to see the original. **Apply** groups the edits into one Undo step. Use **Re-edit Areas…** while the result is current, or **Saved Edit → Save Editable Version** to keep that group for later.

## What’s new in Seyir 4.0.0 (build 79)

### Metadata & Privacy

Open **Image Properties → Metadata & Privacy** for one photo. For a batch, select photos in the folder browser, filmstrip or Quick Grid, then right-click and choose **Metadata & Privacy**.

- **Edit Metadata** opens in **Simple**. In a batch, check the fields you want to change. Unchecked fields keep each photo’s own values. Leave a checked field empty to clear it. For a single photo, use **Clear field** or **Reset** to remove a value or undo an edit.
- Enter dates as `YYYY-MM-DD HH:MM:SS`. **Date taken** can describe the original photograph while **Date digitized** records the scan. **EXIF modified** refers to the embedded date. For location, use signed decimal degrees and select both coordinates when editing a batch. Changing orientation can change how a viewer displays the photo.
- Seyir synchronizes edited fields across the formats that support them. JPEG uses EXIF, XMP and IPTC IIM. PNG and WebP use EXIF and XMP. **Sync** applies the displayed value when sources disagree. In **Advanced**, you can also use it to fill missing copies of an existing value. **Before** and **After** show values read back from each format. Author and Artist are separate credits. Some viewers use Artist as the byline.
- **Remove Location** clears standard GPS and location fields in EXIF, XMP and IPTC. Check captions and visible landmarks separately.
- **Remove Personal Information** removes location, embedded thumbnails, owner and serial numbers, comments, camera maker notes and entire XMP and IPTC records, including titles and keywords. It keeps basic EXIF camera settings, capture time, orientation and color profiles.
- **Remove All Metadata** also clears capture time and camera settings. Keep the orientation and color profile options selected to preserve the appearance. Clearing either can change how the photo looks in a viewer.

Choose **Preview changes** to check each file. **Save as Copy** writes changed files into a folder you choose and avoids name conflicts. **Update Original** requires confirmation and cannot be undone. The review lists unchanged and unsupported files. If you cancel a batch, completed saves remain in place.

Seyir works on the file on disk. Save any pending photo edits first if you want them in the result. JPEG, PNG and WebP files up to 128 MiB are supported. Metadata changes preserve the compressed image data, including JPEG scans, without re-encoding. Archive entries, multi-picture JPEGs and unsafe metadata layouts may need to be exported first.

Open **About Seyir** to check for updates or read **What’s new**. On Microsoft Store installations, a direct link to Seyir in the Store appears when an update is available.

## What’s new in Seyir 3.9.0 (build 77)

### Browse and compare

- Click the image counter and type a number to jump straight to that photo. Hover to scrub through the list. Quick Grid remembers your search, expanded stacks, thumbnail size and scroll position when you return from the photo you opened.
- In Browse, open the sort menu and choose **Include subfolders** to scan the folder tree. Review the results before opening them as a temporary list. A pencil marks photos with a saved edit. Choose **Saved edits only** in the filter to find them.
- In a group comparison, hold **M** over a photo or turn on **Magnify under pointer** to inspect the same detail across the group. After movement stops, Seyir reads detail from the original images. Zoom in and drag with **Option** on macOS or **Alt** on Windows to align one photo. **Fit Image** resets alignment. When two photos remain, you can swap sides.

### Fine-tune a selection

- Drag a handle in **Modify Selection** to see a close-up. In **Select Area**, smooth an irregular outline or use **Refine edge** to look for nearby contrast. A gradient fades the adjustment across the selection. Use the soft eraser to reduce its strength along a brush stroke. Each stroke can be undone.
- Under **Adjust**, save named selection presets for reuse. They remember adjustments, feathering and gradient direction. Each area keeps its own outline and eraser marks.
- In **Edit Image**, use **Copy edits**, open another photo and choose **Paste edits**. Rotation, flips, proportional crop coordinates, resize dimensions and Light & Color settings transfer together. Undo removes the entire paste. Local areas and inserted content stay with their photo.

### Export and collage

- In **Batch export…**, enter a filename template such as `Trip_###` for `Trip_001`, `Trip_002` and so on. Use `{name}` for the source name. For individual image files, choose whether to skip, rename or replace a conflicting destination. **Apply to all** remembers the choice for this run. Seyir protects the selected sources and earlier copies in the batch. Check counts and file sizes when the export finishes.
- In **Arrange photos**, match photos to frame proportions, shuffle the layout or replace all photos with a set of the same size. Select several photos and choose **Match framing** to copy the active photo’s zoom and focus. Under **Aspect ratio**, set a custom canvas from 320 to 6000 pixels per side, up to a 3∶1 or 1∶3 ratio.

## What’s new in Seyir 3.8.0 (build 76)

### Compare a group

Select three to six photos in Quick Grid, the folder browser or the filmstrip, then right-click and choose **Compare Selected**. Two photos still open side by side. In Quick Grid, right-click a stack and choose **Compare Stack** to review it six previews at a time.

Zoom or pan one preview to move the group. The optional **Sharpness** bars compare edge detail within the visible previews. Texture and noise can affect the result. Remove a candidate to narrow the group, use **Undo** to bring it back, or choose **Keep winner** to add a Pick. Removing a candidate leaves the photo and its Pick status unchanged.

### Refine an area

In **Edit Image → Edit Area**, right-click an unlocked selection and choose **Modify Selection**. Drag a handle on the boundary. On polygons, drag a midpoint to add a corner. On a pasted photo this changes the mask while keeping the photo in place. Choose **Done** or press **Esc** to leave the handles. Each drag can be undone.

- Use the arrow keys to move an unlocked area by one photo pixel. Hold **Shift** for ten pixels. Drag an insert to see alignment guides and hold **Alt / Option** to bypass snapping.
- In **Areas**, name the active selection. Editable versions keep these names.
- Right-click an adjustment to **Copy Effects**, then right-click another selection to **Paste Effects**. **Apply to all areas** copies the adjustments and feathering to other eligible areas in one undo step. Locked targets, inserts and retouching strokes are protected.
- Choose **Selection Brush → Follow edges** to limit each stroke to connected colours near its starting point. Raise **Tolerance** to include a wider range.

### Share photos

Open **Batch export…** for selected photos or Picks. Choose whether to use matching saved edits where available. The estimate samples up to three encoded photos with the current settings. **ZIP** packs exported copies into a new archive. Choose an email limit of 5, 10, 20 or 25 MB to fit the whole ZIP using JPEG. Mail providers may add their own message overhead. **Retry failed** processes only failed photos. Retried ZIP entries go into a separate archive. **Open export folder** shows the results.

### Viewing preferences

Under **Settings → Interface → View**, choose a transparency background, double-click zoom and brief photo details. Drag the temporary navigator to move around a magnified photo. Wide panoramas offer **Fit Height** and tall images offer **Fit Width**.

Large supported photos can show a preview during loading. Only the fully decoded image can be edited. Saving thumbnails on disk is optional, with limits from 64 MB to 1,024 MB and a separate clear button. Private browsing bypasses the disk cache.

## What’s new in Seyir 3.7.0 (build 75)

- In **Info Overlay** (default **I**), click the camera, capture date or pixel dimensions to see matching photos. Click the same detail again to remove just that filter.
- In **Edit Image → Edit Area**, right-click a selection and choose **Lock Area**. You can still adjust its effects, and dragging through it can reach an unlocked area underneath. Use **Unlock Area** or the padlock in the area list to move it again. **Copy Selection** keeps transparency outside the selection and briefly shows the copied size.
- In **Save As** or **Batch Export**, use the folder button to start in a favourite folder. Save As suggests names such as `IMG_0241-edited.jpg` and adds a number if a copy exists.
- Under **Settings → Keyboard Shortcuts**, change the keys for Quick Grid, Pick, Smart Review, Compare, Filmstrip, Info Overlay, Focus check, Color Picker and Lock zoom. **Reset** restores the defaults.
- While browsing, Seyir keeps the previous photo visible during loading and preloads nearby photos according to direction and available memory. If the current folder goes offline, Browse offers **Retry** and checks for its return while preserving the active photo and edits.

## What’s new in Seyir 3.6.0 (build 74)

Open **Edit Image → Edit Area** and draw a selection. The floating toolbar keeps its familiar layout.

- Choose an effect under **Adjust**, then use **+** in its settings to add a different adjustment to the same selection. For example, brighten a face with **Light & Color**, then add **Sharpen**. Select a row to edit its settings. Use the eye to compare, the arrows to change the order, or the bin to remove an adjustment. Moving the selection moves all of its adjustments together.
- **Select Area** puts **Copy Selection** and **Lift Selection** first. **Paste into Selection** appears when there’s an image on the clipboard. Right-click or press and hold inside a selection to access those commands, duplicate or remove the area, invert the selection or make it transparent. The menu follows the shape, including any holes.
- **Select Area → Copy Selection** (⌘C or Ctrl+C) copies the visible pixels at full resolution, with transparency around the shape. **Lift Selection** creates a movable copy in the same place. Drag it away to reveal the original underneath.
- **Adjust → Make Transparent** clears the selection. Set the opacity for partial transparency and feather the edges for a softer transition. Save as PNG to preserve transparency.
- **Color Pop** keeps the selected subject in colour and turns its surroundings grey. **Spotlight** brightens it and dims the surroundings.
- In **Clone Stamp**, follow **1 · Choose source** and click the part of the photo you want to copy. In **2 · Paint**, move inside the selection to preview the brush, then click or drag to paint. The crosshair follows the pixels being copied and returns to the chosen source for each new stroke. Use **Change source**, Option-click on Mac or Alt-click on Windows to sample elsewhere. Close the settings to move the selection again.

**Undo** and **Redo** work while you edit. **Apply** groups the changes into one viewer undo step. Choose **Save Editable Version** to keep your individual adjustments and brush strokes for later.

## What’s new in Seyir 3.5.0 (build 71)

- Use the shortcuts shown in **View** even when the image menu is open. **0** fits the image and **1** shows actual pixels in both windowed and full-screen views.
- Look for the teal eye beside **View** and the eyedropper beside **Color Picker**. The blue information icon opens **Image Properties**.
- The **Focus check** hint disappears after a moment. The pink highlights stay on until you press **H** or **Esc**. Collage save confirmations also clear automatically, and moving a group to Trash shows a single Undo notice.
- Applying an edit shows a single confirmation with **Undo**. The message disappears after three seconds. You can still undo the edit from the menu or keyboard.
- Right-click thumbnails in the filmstrip, folder browser or Quick Grid to preview a photo, compare it with the current image, or work with a selection. Select two photos to compare them, or select a group to start a slideshow or export filtered copies. File management stays under **☰ → Manage Images**.

- Open **Folder browser** in Collage to drag photos from **Browse** or **Picks** straight into frames. Click photos to select a group, then drag it or right-click and choose **Add to Collage**. A single drop on an occupied frame replaces the photo. A group fills free frames in order, wrapping around before expanding the layout. Undo reverses the whole drop.
- In the main folder browser, use ⌘-click / Ctrl-click or Shift-click to select photos. Right-click a selected photo and choose **Add to Collage** to start a collage with the selection.
- Drop photos onto an empty collage frame to fill it and the next available frames. The photos stay in place when you save and reopen a partially filled project. **Open Image** and the collage photo pickers filter for supported image formats.
- In **Edit Image → Resize Image…**, drag a slider or type an exact percentage, pixel dimension or file size. Dragging inside a number field selects text without changing the size. Each slider stops at the original size by default. Turn on **Allow enlargement** for larger percentages or dimensions. File size marks adapt to each image. One live preview shows how the pixel dimensions and estimated file size change.
- On Windows, when **About Seyir → Check for Updates** finds an update, **View Seyir in Microsoft Store** opens Seyir’s page directly in the Store app.
- In **Browse**, use **Back**, **Forward**, **Up** or the clickable folder path. Open **Locations** to jump to a connected drive or turn on **Show Hidden Folders**.
- Right-click the photo you’re viewing and choose **Add to Collage** to place it in the first frame. Applied edits and rotation carry over. The folder browser opens alongside the collage so you can add more photos. Choose **☰ → Collage → Create Collage…** to start with an empty layout. **Recent Projects** reopens saved collages.
- **Quick Jump** lets you scan a folder without opening every picture. Hover over the filename and photo count, then drag along the preview bar. Release to open the photo. In full screen, move to the lower left to reveal the count. Quick Grid shows the current date as you scroll through date groups.
- Choose **View → Fit Width** for long pages or **Fit Height** for panoramas. **F9** opens a borderless window. Move to the bottom edge for the usual toolbar, or to the top for a drag handle and exit button. **Esc** returns to your previous layout.
- Tap **K** or choose **View → Color Picker** and click a pixel to copy its HEX value to the clipboard. Shift-click copies RGB. The picker closes and **Copied** appears briefly. To sample several colors, hold **K** while you click and release it when finished.
- In **Edit Area → Select Area**, click with **Magic Wand** and adjust Tolerance to select a connected color. Use **Selection Brush** to paint, add, subtract or intersect. Adjust the brush size and feathering. Undo individual strokes while painting, then choose **Done** to keep them as one edit. Invert the selection, or expand or shrink its edges. Use **Adjust → Light & Color** to change exposure, brightness, contrast, warmth and saturation just inside the selection. Adjust opacity to blend the result.
- After applying areas, use **Edit Image → Saved Edit → Save Editable Version** to keep the latest group on this device. Open the same original at the same location and choose **Restore Editable Version** to edit those areas again. This saves one group per original, including inserts and the image before that group. The existing **Save Edited Version** keeps a separate flattened PNG. Each version has its own delete command.
- Open **Export Preview** in **Save As** or **Batch export** to see the encoded result, dimensions and file size. Click the preview to check detail at 1:1. Use the arrows to inspect other photos in a batch.
- **Copy for Sharing** puts the current image on the clipboard at up to 2,048 pixels on its longest side. To copy a local original into another app, drag its filename from the status bar or hold **Option** on Mac or **Alt** on Windows while dragging the photo. File dragging is unavailable for archives, clipboard images and photos with pending pixel edits or rotation.
- Hover over the icons in **What’s New** to see small demonstrations. The new tools are available in all 23 interface languages. The main toolbar is unchanged.

## What’s new in Seyir 3.4.1 (build 57)

- **Edit Area** gives the photo the space previously used by the fixed top controls. Open **Adjust** on the floating toolbar to choose an effect. Hover over Blur, Pixelate or Solid Fill to preview the result before clicking. **Select Area** holds the shapes and feathering. **Insert** holds photos, text, emoji, stickers, SVG, watermarks and the drawing pen.
- Drag the dotted grip to place the toolbar. Double-click the grip to follow the selection again. Close the small panel to see more of the photo. Select a thumbnail below to return to that area's settings. The bottom row keeps Undo, Redo, Cancel and Apply together.
- In **Edit Area**, combine shapes with **New**, **Add**, **Subtract** and **Intersect**. Use the floating toolbar to preview adjustments and **Highlight Selection** to see which pixels will change. Undo and redo individual edits before applying the whole group.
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

- **What’s new** now walks you through real edits in your language. For example, try changing a shirt’s color while preserving the folds, or blur a face and pixelate a license plate in one pass. Find the guide in **About Seyir → What’s new**.

- Choose **Edit → Edit Area…** or right-click an image and choose **Edit Image → Edit Area…**. Under **Adjust**, blur, pixelate, adjust shadows and highlights, replace a sampled color, convert to black and white, sharpen, fill, or use the Healing Brush for small spots.
- Open **Select Area** and choose **Rectangle**, **Ellipse** or **Polygon** to limit an effect or trim an insert. Click to add polygon points. Double-click, press Enter or click the first point to close the shape. Drag individual points to refine it. The strip above **Apply** shows a live thumbnail for each area. Select a thumbnail to return to that edit.
- Use **Select Area** or the floating toolbar to combine shapes within the active area. **New** replaces the selection, **Add** extends it, **Subtract** cuts holes, and **Intersect** keeps only the overlap. Choose a rectangle, ellipse, polygon or freehand outline. For example, add two ellipses to blur multiple faces together, or subtract a face from a background adjustment. Each completed shape is one undo step. **Add Area** still creates an independent edit with its own settings.
- Use the eye button on the floating toolbar to toggle **Highlight Selection**. The highlight shows which parts of the photo are selected and stays out of copies and exports. The toolbar follows the selection. Drag its dotted grip to reposition it. Hover over an adjustment to preview it, or use the controls on an insert to duplicate, reset or remove it. **Clean preview** hides the highlight and controls. A selection with no overlap is empty. Use **Undo**, **Add** or **New** to recover it.
- On a touchscreen, hold one finger on the photo for about half a second, lift it, then tap **Edit Image → Edit Area…**. The active area keeps its outline and handles while you adjust a setting or move focus away. The guides stay out of the saved photo.
- Drag the round rotation handle to turn the selection and its contents together. **Item only** keeps the frame fixed while turning the insert. For adjustments, rotation moves the mask and leaves the photo upright. Hold Shift to snap to 15° increments or double-click the handle to reset the angle.
- With a mouse, trackpad or touchscreen, choose **Select Area → Draw** to trace a selection and release to close it. Choose **Insert → Draw** for a pen with color, brush size and stroke undo. Choose **Done** to turn the strokes into one movable, resizable insert.
- Under **Insert**, paste an image, add styled text, search 3,944 emoji, paste SVG code, or place a text or logo watermark. Use the **Category** and **Skin tone** icons in the emoji picker to narrow the results without leaving the picker. Adjust opacity or crop a pasted picture independently. Choose **Crop Image** to trim the final composition.
- Choose **Add Area** for a separate selection or **Add adjustment** to reuse the active one. Use **Areas** to select, reorder, hide, duplicate, or remove entries. Drag corners to resize. Hold Alt or Option while moving to bypass snapping. Hold **Compare** to see the original. **Apply** combines all visible areas in one undo step. Individual areas remain editable until Apply.
- In **Edit Area**, use **Undo** and **Redo** beside the thumbnails or the usual shortcuts (Mac **⌘Z / ⇧⌘Z**, Windows **Ctrl+Z / Ctrl+Y**). Each drag, slider adjustment or brush stroke counts once. While drawing, undo individual points or strokes. After **Done**, undo the whole shape or drawing in one step. **Apply** keeps the batch together in the viewer’s history.
- While **Edit Area** is open, **⌘V / Ctrl+V** fits a clipboard image into the selected area, preserving proportions and transparency. In text and SVG fields the same shortcut pastes text.
- **File → Saved Edit** shows the commands that apply to the current photo. Save an edited copy, restore it later or delete the saved version without changing the original file.
- **File → Open → From Clipboard** opens a clipboard image in its own right with **⌘V / Ctrl+V**.

## What’s new in Seyir 3.3.1 (build 44)

- **File → Open** brings images, folders, ZIP archives, collage projects and recent images together. Use **⌘O / Ctrl+O** to go straight to the image picker.
- Choose **File → Collage** in the menu bar or **☰ → Collage** to create a collage or reopen a project. The Picks panel and Quick Grid still have their selection shortcuts.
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

- Press **G** for Quick Grid and **P** to pick 2–9 photos. Choose **Create Collage…** in the grid to use those Picks. With no Picks, the grid uses photos opened together or opens an empty collage. Seyir reads the saved photos, including images in ZIP and CBZ archives. Save any edits you want to include first.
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
- Open **☰ More Tools** for **Manage Images**, **Collage** and **Picks**. Right-click the displayed photo for actions that apply to it, including **Edit**, **Add to Collage** and **Copy Image**. Choose **View** for zoom, **Fit Image** and **Actual Pixels**. Find saved versions under **Edit → Saved Edit** when available.
- Under **Collage**, choose **Create Collage…** to start in the editor. Browse templates and themes, then drop photos onto an empty frame or click it to choose files. Multiple photos fill empty frames in order, wrapping to the beginning. Drag a photo to an empty frame to move it. Use **Add photos…** on a new collage to fit the layout to the photo count automatically.
- **Create from Picks…** uses Picks in the current list. **Create from Selection…** uses selected folder photos, checked Picks or photos opened together. **Photo Wall** starts with that selection or an empty wall. Use **Open Collage Project…** or **Recent Projects** to continue a saved project. The native menu bar also offers **File → Collage**.
- **Browse** has its own Back and Forward history for folders visited in this window. Use **↑** to move up one level or click a folder in the path. On a narrow panel, **…** reveals earlier folders. Private browsing pauses folder history.
- Use **Locations** (the drive icon on narrow panels) to jump to Home, Desktop, Documents, Pictures, Downloads, external drives and mounted network shares. Reopen it to refresh the list. **Locations → Show Hidden Folders** toggles hidden directories and remembers your choice. **Open Folder…** opens the system picker.
- In **Browse**, click the star beside the current folder name to save it. **Favourites** appears above the folder contents once you save a folder. Click the heading to collapse it. Seyir remembers that choice across launches.
- Up to three favourites appear here, with pinned folders first. Use **…** on a folder to pin, unpin or remove it. **Undo** restores the last removed favourite. For a larger collection, choose **See all** to search and sort the full library, then **Done** to return. Filmstrip has a compact Favourites menu.
- Choose **Folder Covers** beside the Favourites heading for previews of up to three images per folder. Seyir remembers the view and pins across launches.
- Widen **Browse** with Favourites expanded to enter **Split View**. Choose a favourite on the left to preview its contents on the right. Click a thumbnail to open that photo, choose **Open folder** to browse the directory, or close the preview to return to the current folder. **Picks** keeps its own tab. Collapsing Favourites gives the grid the full width of the browser.
- Press **⌘F** on Mac or **Ctrl+F** on Windows to search image filenames in the current folder. Use ↑ / ↓ to choose a match and Enter to open it. The viewer’s arrows then browse the full folder. Reopening a folder or Favourite selects its last viewed image, including after relaunch. Seyir remembers the 256 most recently viewed folders.
- Select or drop several images to browse just those files in the order Seyir receives them. Choose **View → Filter** or open the folder browser’s sort menu to narrow the list by filename, extension (such as `.jpg`), orientation, or Picks. Click the × on the count above the image to return to the full folder. In folder view, Seyir checks for added and removed files in the background.
- Press **P** to pick a photo or remove its checkmark. Picks appear on thumbnails and stay on this device across launches. Right-click the displayed photo to **Pick** or **Unpick** it. Open **☰ → Picks** for **Show Picks Only** and **Copy Picks to…**. Choose a favourite or another destination to copy the saved originals with their metadata.
- **File → Open → Recent Images** remembers up to 12 opened images across launches. Choose **File → History → Clear Recent Images** to empty the list. **Private browsing** pauses updates to recent images and last-viewed folder positions for this window until you turn it off or close the window. Picks and Favourites still work.
- The window title shows the current filename. The status bar shows its position among the folder’s images. In full screen and Floating Controls, a temporary caption shows both. Move the pointer to the lower-left corner to see it again.
- **← / →** or the mouse’s side buttons browse in the selected order. With the Folder Browser’s file list visible, **↑** opens the previous image and **↓** opens the next. They follow the displayed order, skip subfolders and work inside ZIP and CBZ archives. **Home** and **End** jump to the first and last images.
- Arrows, swipes, and navigation buttons wrap from last to first and first to last. Turn off **Settings → Playback → Loop folder browsing** to stop at the ends. Slideshow looping has its own setting. The folder sidebar can sort by natural filename order, most recently modified, or **Date taken**. Date taken uses EXIF capture times, newest first. Images without a valid date come last.
- On a touchscreen, press and hold an image with one finger to open its context menu. Lift your finger, then tap a command. Swipe left or right at Fit zoom to browse the next or previous image. Double-tap a fitted photo to zoom in around your finger and double-tap again to return to Fit. Pinch to zoom around your fingers, then drag with one finger to pan a zoomed image.
- Press **C** or choose **View → Compare Side by Side** to pin the current image on the left. Browse and edit on the right. Zoom and pan in either pane to move both views together. **Swap sides** changes the layout. Hold **B** to see the pinned image in the active pane, then release to switch back. **Keep winner** pins the active photo and advances to another image. Press **C** or **Esc** to return to the active photo.
- Animated GIF, PNG and WebP images play automatically. Press **Space** to pause or resume. During a slideshow, Space controls the show. Editing works on the displayed frame. Use **Save As…** to export it as a still image.
- Right-click a still photo and choose **View → Magnifier** to inspect the point you clicked. In **Light & Color**, use **1:1** (the magnifying glass after zooming in) to see the same detail with your live adjustments. Tap **M** to toggle the lens, hold **M** for a quick look, or press **Esc** to close just the lens.
- Click the photo or drag the lens to move it. Drag a corner to resize it. Scroll or pinch over the lens for any zoom from 100% to 800%. The **−** and **+** buttons step through 100%, 200%, 400% and 800%. Click the percentage or double-click inside the lens to reset to 100%. At 800%, use the grid button to see individual pixel boundaries. The controls fade when idle. Seyir remembers the magnification, lens size and grid preference. These controls leave the main view, image and exports unchanged.
- Press **Z** or choose **View → Lock Zoom While Browsing** to keep your zoom level as you move between images. **Keep zoom and position** also preserves your relative position wherever the image extends past the window. Fit mode fits each new image to the window.
- Right-click a thumbnail in the folder browser, filmstrip or Quick Grid for **Quick Look**, **Compare with Current**, **Pick** or **Unpick**, **Add to Collage**, **Copy Image**, **Image Properties**, and **Reveal in Finder** or **Reveal in Explorer**. Compare pins the clicked photo beside the image you’re editing. Quick Look closes with Space or Escape.
- Use ⌘-click on Mac or Ctrl-click on Windows to select individual thumbnails. Shift-click selects a range. Right-click any selected photo to work with the group. Right-clicking outside the selection acts on that photo alone. You can pick or unpick the group, start a collage, or play a slideshow of just the selected photos. **Compare Selected** opens two photos side by side or three to six in a group.
- **Apply Filter…** previews a filter on the selected photos. Choose a filter and a destination folder to export copies from the saved originals. The default is full-resolution PNG.
- Press **T** or choose **View → Show Filmstrip** to show the folder’s images beneath the canvas without switching layouts. Press T again to hide them. Floating Controls also offers this command under **More Tools**. The strip starts hidden and remembers your choice. In the dedicated Filmstrip layout, T controls the existing folder strip. Full screen and slideshow hide it temporarily.
- **Settings → Interface → Language** changes the main controls and menus immediately and remembers your choice. On first launch, Seyir uses a supported system language and falls back to English. The 23 options are English, English (GB), Arabic, Bulgarian, Simplified Chinese, Dutch, Finnish, French, German, Greek, Hebrew, Italian, Japanese, Korean, Norwegian Bokmål, Polish, Brazilian Portuguese, Russian, Spanish, Swedish, Thai, Turkish and Vietnamese. Some diagnostic messages and system dialogs may remain in English.
- **Settings → Interface → Thumbnail size** sets Small, Medium, or Large previews in the folder browser, Filmstrip, and Contact Sheet.
- Double-click to switch between **Fit** and **1:1** at the pointer. Hold the middle mouse button for a temporary close-up. Zoom from 10% to 1000% with the toolbar or scroll over the image. Drag to pan along any axis where the image extends beyond the viewing area. Each axis stays centered when it fits. Click **Rotate** to turn the image 90° clockwise. Right-click the image and choose **Edit** for Adjust, Light & Color, Crop, Resize, flips and Edit in Bediz. Use the slider for fine rotation. After a rotation, the reset button appears between the two quarter turns.
- **Edit → Crop…** starts with **Rectangle**. Drag to frame the photo, or choose **Ellipse** and drag an oval. Both support Free, Original, Square, 4:3, 16:9, 4:5 and 9:16 framing. Choose Square with Ellipse for a circle.
  - **Polygon** lets you click or tap each corner. Backspace undoes the last point. Click the first point, double-click the last point, press Enter or choose **Done** to close the shape. With **Lasso**, trace the outline and release to close it.
  - Drag inside a finished shape to move it or drag a corner to resize it. Use **Straighten** with the grid to level the photo. **Trim empty corners** keeps the crop inside the rotated image. **Apply Crop** commits rotation and cropping together as one undoable edit.
  - The output fits the rectangular bounds of the shape. The checkerboard shows where pixels will be transparent. Use **Save As…** and choose PNG or WebP to keep transparency. JPEG fills transparent areas with white.
  - For more than one cutout, finish the first shape and choose **Add Crop**. Draw the next one with any of the four tools. Select a finished crop on the photo or use its number in the dropdown, which also works when crops overlap. **Remove Crop** removes just the selected region.
  - **Single image** keeps the regions in place and makes the gaps transparent. **Apply Crop** applies them together in one undo step. **Separate images** → **Save Crops…** saves numbered PNGs in the folder you choose, in creation order. The photo stays open with its earlier edits intact. Existing files keep their names and contents.
- **Edit → Resize…** shows one live preview with the original dimensions, file size on disk, new dimensions and estimated change in KB or MB. **Apply Resize** makes one undoable edit. Your original stays on disk until you choose to save.
  - **By Percentage** scales width and height together from 1% to 100%. At 50%, each side is half as long and the picture has a quarter as many pixels.
  - **By Dimensions** lets you drag the slider up to the original longest edge, click a pixel mark or type an exact width or height. Both dimensions stay in proportion. Double-click the slider to restore the original dimensions.
  - **Allow enlargement** unlocks percentages up to 200% and larger pixel dimensions. Enlarging can reduce sharpness. The switch starts off each time you open Resize Image. Turning it off restores the original dimensions if you enlarged the image.
  - **By File Size** adapts the slider marks to the original file size. Drag the slider, click a mark or type a limit in KB or MB. Double-click to reset to 1 MB or the original file size, whichever is smaller. Clipboard images use their full-size PNG estimate. Seyir keeps the proportions and never enlarges the image in this mode. For the measured result, use **Save As…** at the new image’s full size, in the format shown (JPEG, PNG or WebP), with metadata removed. Other source formats use PNG for the estimate. Keeping metadata, changing formats or editing further can change the file size.
- **Edit → Light & Color…** opens a draggable palette with a live preview. Scroll sideways or use the arrows to choose Natural, Vivid, Warm, Cool, Mono, Portrait, Landscape, Golden Hour, Vintage or Dramatic. **Auto Enhance** also adapts to shadows, highlights, muted colours and colour casts. **Auto Greyscale** converts the image to monochrome and adjusts the tones.
- **Strength** scales a preset from the original at 0% to full effect at 100%. Editing a slider makes the current mix the new 100% setting. A preset opens the tab with its strongest adjustment. A dot marks each tab with a nonzero slider. Fine scale marks appear while you drag a slider and disappear when you release it. Double-click a slider to reset it, or click it and use the mouse wheel for fine adjustments.
- **Light** adjusts exposure (up to two stops in either direction), brightness, contrast, shadows, highlights, whites and blacks. **Color** adjusts warmth, tint, saturation and vibrance. **Detail** controls clarity, dehaze, vignette, sharpness and noise reduction. Use **…** to copy, paste or save adjustments. The histogram button in the header opens an RGB histogram sampled from the preview. It starts collapsed.
- Hold **Compare** to see the image as it was when the palette opened. Use the split button or **Shift+O** to drag a divider while adjusting sliders. **Esc** exits split view first. **Reset** clears all 16 adjustments. **Esc** or **×** asks what to do with pending adjustments. **Apply** commits the full-resolution result as one undoable edit.
- **Undo** and **Redo** are in **Edit**, **More Tools**, and the image context menu. They step through rotations, crops, flips, and color adjustments on the current image. A rotation slider drag counts as one edit. **Edit → Revert to Original** restores the loaded image and clears rotation in one undoable step. It leaves metadata and the file on disk alone. Use **Ctrl+Z** and **Ctrl+Y** on Windows, or **⌘Z** and **⇧⌘Z** on Mac. Choose **Save Image** to write the current result. Before you leave an edited image, Seyir prompts you to save, discard, or cancel. **Save As…** writes a separate copy. Opening another image starts a fresh history.
- Right-click an image and choose **Copy Image** for a full-size copy at its displayed angle, or choose **☰ → Manage Images → Copy Resized…** to set a size. **⌘C** on Mac or **Ctrl+C** on Windows also copies the full-size image. **Save As…** exports PNG, JPEG, or WebP with the same resize choices. Both offer percentages and custom dimensions that preserve the aspect ratio.
- In **Save As…**, choose **Email** (1280 pixels) or **Social media** (2048 pixels) to limit the long edge without enlarging smaller photos. **Sharing → Target size** adjusts JPEG quality and, if needed, reduces dimensions to stay within the chosen limit. Exports remove embedded personal metadata by default. Turn off **Remove personal metadata** to keep supported EXIF and XMP from compatible JPEG, PNG and WebP originals.
- Choose **File → Batch export…** to export the Picks in the current list. If that list has no Picks, Seyir uses the active selection or filtered results. Review the count, choose JPEG, PNG or WebP, then select a destination. Batch export can use saved edits, asks how to handle existing image filenames and allows cancellation between photos.
- **Save Image** applies the displayed edits to supported single-image PNG, JPEG, and WebP originals after confirmation. **Print** opens the system print dialog for the displayed image.
- **Copy File to Folder…** and **Move to…** in **Manage Images** let you select a favourite folder or browse for a destination. Both transfer the original file under its existing name and protect existing destination files. Copy keeps you in the source folder. Move keeps the image open in its new folder.
- **Manage Images → Duplicate** opens an independent copy beside the original, using names such as `Photo copy.jpg` and `Photo copy 2.jpg`. Unsaved edits carry over to the open copy.
- **Manage Images** also includes **Rename…** and **Move to Trash**. Rename keeps the extension. Move to Trash advances in folder order, following the browsing loop setting. Click **Undo** in the notification or choose **Manage Images → Undo Move to Trash** to restore the most recently trashed image. Undo remains available during the session.
- **Image Properties** shows dimensions, format, file size, modification date, and available EXIF or color profile information. Reveal the source in Finder or Explorer from the same panel.
- **Image Properties → Metadata & Privacy** lets you edit tags and capture time or remove private information. Preview the changes and save a copy or confirm an update to the original. Seyir skips files that have changed since preview.
- **Edit in Bediz** sends supported originals to a Bediz build with file handoff support. Viewer-only formats and pixel edits open as a rendered PNG copy. With a rotated, supported original, choose **Open original** or **Open rendered PNG copy**. Installed older builds offer **Copy and open Bediz**, followed by Paste.
- With the image focused, **Shift+F10** opens its context menu. **Edit** has keyboard focus. Press **→** and then **Enter** to open **Adjust…**.
- **Slideshow** plays the current folder in order by default. Turn on **Shuffle** to start from the current image and visit each photo once per pass. Previous retraces the shuffled order. Set the default in **Settings → Playback**, or change shuffle, interval, loop, and transition during playback. Escape ends the show. **Full Screen** hides the viewer controls and leaves the image context menu available. Use **← / →** to browse in full screen. Escape or F11 returns to the window.

Open **Settings** from **More Tools**, or with **⌘+,** on macOS or **Ctrl+,** on Windows. **Interface → Appearance** offers **System** (the default), **Light**, and **Dark**. System follows the operating system as it changes. The choice applies immediately and is remembered across launches. **Interface** also switches among six layouts and controls the folder and properties panels. **Floating Controls** provides an icon-only dock. Open **More Tools** with the **☰** button at the right end of the toolbar or floating dock. In **Tool Rail**, look just below the Seyir logo. Hover over the button for a short tip. Image Properties starts off by default. **Playback** sets folder and slideshow transitions independently, along with the slideshow interval and looping.

### Help and updates

Choose **Help → Feature Guide** or **☰ → Help → Feature Guide** to open the [illustrated guide](https://seyir.gokcol.online/features.html) in your default browser. The guide is in English. You can also find the link in command search and at the top of **Help & tutorials**.

Press **F1** or open **Help → Help & tutorials** for offline keyboard shortcuts and short guides to finding tools, adjusting photos, using layers and saving edits.

Use the **Seyir** menu on Mac, **Help** on Windows, or **☰ → Help** on either platform to open **About Seyir**, **What’s New** or the update action. Command search also finds these actions. **Settings** still links to **About Seyir**. Click the version to copy the product, version and build details.

**What’s New** includes highlights and expandable notes for previous versions, all available offline. After an update, the start screen shows the highlights once in your language. Opening a photo directly leaves the card for your next visit to the start screen. Close it with × or choose **Choose from 23 languages** to open language settings.

**Check for Updates…** checks GitHub Releases for direct Mac and Windows downloads, including portable copies. Microsoft Store installs check through Microsoft. Other Windows packages explain when Store checks are unavailable. The Mac App Store edition offers **Open Mac App Store** and leaves updates to Apple.

Where available, **Check automatically once a day** starts off. You can enable it in **Updates**. A small dismissible message lets you review an available update on the start screen or in **☰**. Seyir never installs an update itself. **About Seyir** and **What’s New** offer an optional link to star the GitHub project or review the Microsoft Store edition.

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
| Windows x64 | Run `cargo build --locked --release --target x86_64-pc-windows-msvc` to build the standalone executable with the Visual C++ runtime linked statically. With Inno Setup 6 installed, run `packaging/windows/bundle-setup.ps1 -ExecutablePath target/x86_64-pc-windows-msvc/release/seyir.exe` to build Setup. |

The **Native builds** GitHub Actions workflow runs tests on both platforms and uploads the macOS and Windows packages. GitHub requires sign-in to download workflow artifacts.

For a source check, run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked --all-targets`.

## Emoji credits

Seyir bundles [Twemoji 17.0.3](https://github.com/jdecked/twemoji/tree/v17.0.3), artwork by Twitter and other contributors under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The SVGs are compressed for distribution and rendered at the chosen size. Emoji names and search terms use [Unicode Emoji 17](https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt) and [CLDR 48](https://cldr.unicode.org/). See the [Unicode license](assets/emoji/Unicode-LICENSE.txt), [graphics license](assets/emoji/LICENSE-GRAPHICS) and [catalog builder](scripts/emoji_catalog.py).
