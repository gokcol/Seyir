# Seyir privacy policy

Effective 25 December 2026

Seyir is a desktop image viewer by Orhan Gökçöl. This policy covers the macOS and Windows editions, including the Microsoft Store edition.

## Images, metadata, and folders

**Metadata & Privacy** processes the selected files on your device. Previewing changes leaves files untouched. Saving a copy preserves the source, including its metadata. Updating originals replaces each confirmed file individually. These operations apply only to embedded data in those files. Separate sidecar files, backups, saved projects, and previously shared copies can still contain the original information.

**Remove Location** targets standard location tags. Place names in captions, file names, proprietary camera data or the picture itself may still identify a location. **Remove Personal Information** also clears embedded XMP and IPTC records, maker notes and comments. **Remove All Metadata** can retain orientation and color profiles. Review the resulting copy before sharing.

Seyir reads files in the folders you browse and opens and processes images on your device. Image metadata may contain personal information. Seyir reads metadata to display image properties and writes changes to supported files when you choose to save them. Viewing, editing, and exporting images do not send your files or metadata to the developer. Seyir requires no app account and has no in-app advertising, analytics, or automatic crash-report uploads.

## Preferences and recent images

Seyir checks the open local photo and visible thumbnails for changes made by other apps. It uses local file information and skips files marked online-only for automatic image reloads.

**Saved filters** stores names and search criteria, including any keywords you specify, in `saved-filters.json`. **My templates** stores the metadata fields and values you select in `metadata-templates.json`. These may include names, dates or coordinates. You can remove saved filters and templates from their respective menus. **Copy Metadata** and recent keyword suggestions stay in memory in the current window. Private browsing hides these tools. **Paste edits** remembers which categories you selected in `paste-edits.json` outside private browsing.

Seyir stores your preferences and paths for up to 12 recently opened images in per-user application data. File and folder names in those paths may contain personal information. On macOS, the files are in `~/Library/Application Support/io.github.gokcol.Seyir`. On Windows, they are normally in `%APPDATA%\gokcol\Seyir\config`. Windows may store this data in package-specific storage for the Microsoft Store edition.

If you turn on **Save thumbnails on disk**, Seyir stores small image previews in the local `thumbnails-v1` folder under the application data directory. The previews can reveal image content. Their filenames are derived from the source path, file size, modification time and thumbnail size. The cache is off by default. Private browsing bypasses it. Turning the option off stops further use. Choose **Settings → Interface → View → Clear thumbnail cache** to remove the stored previews.

Seyir stores the paths of photos you mark as Picks in a local file named `picks`. Picking a photo leaves the image file unchanged. Seyir also remembers window size and position, favourite folders, the last image viewed in up to 256 folders, and interface choices such as language and filmstrip visibility. The local file `whats-new-version` stores the version number used to show release highlights once after an update. Seyir sends no usage history to the developer.

Seyir saves display preferences for up to 128 folders in `folder-views.json` and the paths of chosen stack covers in `best-shots.json`. Private browsing pauses these saves. Named export presets in `export-presets.json` include your metadata preference. Named selection presets in `selection-presets.json` store the name, adjustment settings, feathering and gradient direction. They contain no photo pixels or source paths. **Copy edits** holds whole-image adjustments in memory inside Seyir. My Stickers saves local PNG copies in `Stickers`. Remove a sticker from its context menu. A collage project or recovery draft with a watermark includes its own copy of the artwork. Clearing recent images leaves these items in place. Recent colors stay in memory. The last editable group of image areas stays available in memory while you work.

**Recover edits** uses a temporary local draft in the application data folder under `photo-recovery`. A draft can include edited pixels, inserted content, selections and adjustments, including details hidden by a crop or blur. For a regular photo, the name uses fingerprints of the source path and image. For an opened `.seyir` project, the name uses fingerprints of its path and saved file revision. A draft of adjustments on the saved project base reuses the original pixels from the project when reopened. Other edits may require a separate copy of the pixels in the draft. A normal close, discarding the work or enabling private browsing clears the current working draft. Private browsing skips recovery reads and writes. Clipboard-only images and photos inside archives are excluded.

After an unexpected exit, reopen the same file to recover or discard the draft. Closing the prompt leaves it available. Seyir keeps up to three inactive photo drafts within 256 MiB. It removes expired drafts older than seven days during recovery cleanup. These limits exclude files in use by other windows. Manually saved versions are separate.

When you open **Browse → Locations**, Seyir checks for local cloud folders and mounted drives. It uses file status information from your operating system to mark online-only photos. Opening or saving a synced file may download or upload it through your cloud provider under your sync settings. Seyir does not collect cloud credentials.

**Save Editable Version** stores a local `.seyir` project in the application data folder under `local-edits`. Opening an older `.areas` version leaves it unchanged. Choosing **Save Editable Version** replaces it with a `.seyir` project after the new file is saved. The project includes the full-resolution image before the last group of edits, full-image and area adjustments, and inserted content. It can contain details hidden by cropping, blur or pixelation. The file stays on your device until removed, even if you move or delete the original. Open the original at its saved location and choose **Edit Image → Saved Edit → Delete Editable Version** to remove it. Exported pictures and clipboard copies do not include the editable document. Dragging an original file to another app shares the original file, including any embedded metadata.

**Save Edited Version** keeps a full-resolution PNG of the edited image in the application data folder under `local-edits`. To remove the copy, open the original and choose **Edit Image → Saved Edit → Delete Saved Version**. It can contain personal content even if the source image is later deleted. The filename uses fingerprints of the source path and pixels. Named adjustment presets are stored in `presets.json`. These files persist until removed. Clearing recent images leaves saved versions and presets in place. The separate Mac previews use their own shared Seyir Preview profile.

When you quit with an unfinished Smart Review, Seyir can save its photo paths, position and rejections locally for you to resume. Named Picks collections store photo paths. Collage recovery saves a local draft with layout, captions and references to source photos or a saved project. Saving a project or deliberately discarding the draft clears the corresponding recovery file. Private browsing pauses review and collage recovery saves. Duplicate and similar photo searches read candidate files on your device and keep results in memory. Subfolder scans run only when requested.

When you choose **Add to Collage** on an edited, rotated, animated or pasted image, Seyir keeps a temporary PNG of the displayed pixels on your device so the collage can use them through undo and redo. Closing the editor normally removes this copy. An unexpected exit can leave it in the temporary folder. A saved collage project includes its own copy.

Browse keeps a separate Back and Forward list of visited folders in memory for the current window. Private browsing pauses that list. Clearing recent images also clears this navigation list.

Image history is held in the `recent-images` file. View it through **File → Open → Recent Images** or clear it through **File → History → Clear Recent Images**. Clearing this list leaves folder positions, Picks and Favourites in place. **Private browsing** pauses recording recent images and folder positions for the current window. It ends when you turn it off or close the window. Explicit Picks and Favourites are still saved.

Seyir stores the paths of up to 12 recently opened or saved collage projects locally in `recent-projects`. Private browsing hides this list and pauses updates to it. Choose **Collage → Recent Projects → Clear Recent Projects** to remove the list. This leaves your project files and recent images intact.

**Save As…** and **Batch export…** remove embedded personal metadata by default. Turning off **Remove personal metadata** may include location and other personal information in compatible exports. File copies, including **Copy Picks to…**, retain the original metadata. Exported images stay in the folders you choose. Local storage is protected by your operating system permissions and any disk encryption you enable. If you choose a shared, network, or synced folder, access and syncing are governed by that service and your settings.

## Copying, printing, and opening in Bediz

If you copy an image, Seyir puts the image onto the system clipboard. Other apps and any enabled clipboard-sync service may be able to access it. Printing sends the image through the printing service and to the printer you choose.

If you choose **Edit in Bediz**, Seyir sends your selected image to a compatible, locally installed Bediz editor. Depending on the action, it passes the path of the original file, writes a rendered PNG in the system temporary folder, or copies the image to the clipboard and opens Bediz for manual paste. A rendered temporary copy can remain on disk until it is removed. Bediz handles images it receives under its own [privacy policy](https://github.com/gokcol/MyImage/blob/main/PRIVACY.md).

## Update checks and external links

**What’s New** and the tutorials are bundled with Seyir. Reading them works offline. **Check for Updates…** in a direct download on Mac or Windows contacts GitHub’s public release API. GitHub receives ordinary connection information, including your IP address and Seyir’s update-check user agent. Microsoft Store copies use Microsoft’s Store service to check their own package. The Mac App Store edition leaves updates to Apple and makes no independent checks. Update requests exclude photos, metadata, project contents and file paths.

Automatic checks in supported editions are off by default. If you enable them, Seyir checks at most once per 24 hours. It stores your choice and the time of the last attempt locally, including attempts that failed. You can turn checks off in **Updates**. Your operating system’s own Store preferences remain separate.

**Feature Guide** opens the public guide at seyir.gokcol.online in your default browser only when you choose it. Seyir passes only the guide address to the browser. It includes no photo, file path or edit details.

Links to the project, Store, support and privacy pages open only when you choose them. These services handle requests under their own privacy policies. Seyir does not track link clicks or submit ratings.

## Contact

For privacy or support questions, contact [orhan.gokcol@hotmail.com](mailto:orhan.gokcol@hotmail.com). Please avoid including private images or personal details in public GitHub issues. Changes to this policy will be published on this page with an updated effective date.
