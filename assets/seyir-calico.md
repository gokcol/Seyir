# Seyir Calico

The built-in image generation tool created [the master PNG](seyir-calico.png) using the first Seyir Calico concept and the Bediz and Ashina icons as references. The cat watches a landscape, so its silhouette differs from Bediz’s front-facing cat holding a screen.

From the repository root on macOS, run these commands to regenerate [the in-app icon](seyir.png), [macOS ICNS](../packaging/macos/Seyir.icns), [Windows ICO](../packaging/windows/Seyir.ico), and [MSIX logos](../packaging/windows/msix/Assets).

```sh
cargo run --locked --example platform_icons
iconutil -c icns target/Seyir.iconset -o packaging/macos/Seyir.icns
```

## Generation prompt

Redesign this square desktop icon for Seyir, a photo viewer. The first image is the design to replace. The second and third images are sibling apps Bediz and Ashina, shown ONLY to establish the shared illustrated calico coat and polished icon quality. Seyir must have an instantly different silhouette from the siblings even at 32px. Change the pose, palette, scene and composition completely.
Create a single luminous edge-to-edge landscape photograph within a large rounded-square macOS app tile with a transparent exterior. The photograph IS the background tile, with no additional picture frame. A beautiful big glowing butter-yellow setting sun on the left against a coral apricot sky fading through soft orchid into deep indigo at the top. Bold layered mountain silhouettes in violet, midnight navy and deep teal, with one bright turquoise lake and a short trail of gold sunlight reflected in it. Keep these landscape shapes spare and iconic, clean rounded curves, one strong sun disc, minimal detail.
In the LOWER RIGHT foreground, place one adorable seated calico cat seen FROM THE BACK, peacefully looking slightly left at the setting sun. The cat's back silhouette, two distinct triangular ears and prominent curved fluffy tail wrapping left across the bottom edge should read instantly. White cream fur with very clear large orange and dark charcoal-black asymmetrical patches. Warm sunset rim light. Cat occupies roughly the right 45% of the width and lower 66% of the height. Show the back of its head, white nape, back and tail. No face, no front view, no eyes looking out, no paws gripping anything. The main visual metaphor is a little viewer enjoying the scenery. This should be a beautifully crafted, richly colored, dimensional illustration with broad graphic shapes and soft premium shading. Keep the visual hierarchy strong and legible at small sizes.
Center the rounded square on a 1:1 canvas with an even 6% transparent margin all round. Nothing extends beyond the rounded square. Real alpha transparency outside the tile, opaque artwork inside. No focus brackets, no camera, no screen, no held photograph, no white frame, no border, no text, no letters, no watermark or preview sheets. Deliver one finished app icon.
