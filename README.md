# SketchDown

SketchDown is a free, open-source 3D modeler for Windows and macOS, written in Rust. Draw a closed outline to create a face, then push or pull it into a solid. Open a SketchUp model, take a section through it, and export a scaled drawing.

**[Download SketchDown](#download)** · [Example interiors](#example-interiors) · [Draw your first model](#draw-your-first-model) · [File formats](#file-formats) · [Keyboard shortcuts](#keyboard-shortcuts) · [Report a bug](https://github.com/gumusayadem9-cmd/sketch-down/issues/new)

[![Mora café with terracotta arches, a fluted green counter and sunlit tables](docs/interiors/mora-interior.png)](#example-interiors)

*Mora Café · Rendered from a SketchDown model. [Explore the project](#example-interiors).*

## Download

| Platform | Download | Installation |
| --- | --- | --- |
| Windows 10 or 11, x64 | **[Windows installer][setup]** | Run the installer. The setup wizard is in Turkish. |
| Windows 10 or 11, x64 | **[Portable EXE][portable]** | Run the executable directly. No installation required. |
| macOS 12 or later, Apple Silicon | **[Apple Silicon DMG][apple]** | For Macs with an Apple M-series chip. |
| macOS 12 or later, Intel | **[Intel DMG][intel]** | For Macs with an Intel processor. |

**On a Mac**, check **Apple menu → About This Mac** to identify your processor. Open the DMG and drag SketchDown into **Applications**.

**To switch to English**, open **Ayarlar → English** in SketchDown. You can switch back to Turkish from the same menu.

The Windows executables have no publisher signature. The Mac apps are ad hoc signed and have not been notarized by Apple. Your operating system may display a warning. Compare the downloaded file’s SHA-256 hash with the [published checksums][checksums].

[Latest release notes][release] · [All releases](https://github.com/gumusayadem9-cmd/sketch-down/releases)

## Example interiors

**[Download all three models (ZIP)](https://github.com/gumusayadem9-cmd/sketch-down/raw/refs/heads/main/examples/SketchDown-Interiors.zip)** · [Browse individual files](examples/)

Unzip the archive and open a `.skd` file in SketchDown. Each project includes saved camera views. The previews use external lighting and rendering applied to SketchDown OBJ exports, so shadows and shading will look different in the editor.

### Mora Café

Open `Mora.skd` and switch between four views to see how the counter, window seats and tables fit together. Try editing one chair component to change the matching chairs throughout the café.

| Coffee bar | Café layout |
| --- | --- |
| ![Espresso machine and pendant lights in front of arched shelves](docs/interiors/mora-bar.png) | ![Cutaway showing the café seating and glass storefront](docs/interiors/mora-plan.png) |

### Two smaller spaces

| Design studio · `Studio.skd` | Reading nook · `Library.skd` |
| --- | --- |
| ![Teal desk drawers, an orange chair and a wall of open shelves](docs/interiors/studio.png) | ![Olive sofa, pendant lamp and bookcases around a wood panel wall](docs/interiors/library.png) |
| Rearrange the desk and shelves to try another workspace layout. | Move the coffee table or change the sofa color to explore a different palette. |

## What changed in v0.1.2

- **Live line lengths.** Press **L**, click the start point, point in a direction and type `120cm`. The preview updates as you type. Press Enter to commit.
- **Edit last line.** Click **Edit last line** before starting another operation, enter a new length and press Enter. Escape cancels the edit.
- **Centimeters for new settings.** Existing preferences and saved document units are preserved.

## What changed in v0.1.1

- **Windows graphics fallback.** SketchDown tries your normal OpenGL driver first. If graphics initialization fails, it retries with the bundled Mesa software renderer. This runs on the CPU and can be slower on large models.
- **Windows runtime included.** Both x64 downloads include the Visual C++ runtime needed by SketchDown. You do not need to install it separately.
- **Mac disk images.** Intel and Apple Silicon Macs now have separate native downloads.

<details>
<summary>Windows troubleshooting — try software rendering manually</summary>

To test the portable version with Mesa, open PowerShell in the folder containing the EXE and run the following commands.

```powershell
$env:SKETCHDOWN_GRAPHICS = "software"
.\SketchDown-Portable.exe
```

The setting applies to that PowerShell session. Close it and start SketchDown normally to return to automatic selection. Mesa uses temporary files in your user profile and leaves the system graphics driver unchanged.

</details>

## Draw your first model

1. Press **R** and click two opposite corners to draw a rectangle.
2. Before changing tools, type `3m;4m` and press **Enter** to set the footprint to 3 × 4 meters.
3. Press **P**, click the face, move the pointer up, then type `2.5m` and press **Enter**.
4. Drag with the middle or right mouse button to orbit. Hold **Shift** while dragging to pan. Scroll to zoom.
5. Save the model as an `.skd` file. Press **Shift+Z** to fit the entire model in view.

## File formats

| Format | Open or import | Save or export |
| --- | --- | --- |
| SketchDown (`.skd`, JSON) | Yes | Yes, native project format |
| SketchUp (`.skp`, version 3 and later) | Yes, with limitations | No |
| COLLADA (`.dae`), OBJ, binary glTF (`.glb`), STL, DXF | Yes | Yes |
| PNG | As a texture | Current view, optionally with transparency |
| JPEG | As a texture | — |
| PDF, SVG | — | Drawings on A4 through A0 paper |

Drag a model into the window to open it. For a drawing at a scale such as 1:50, switch to parallel projection before printing or exporting.

### Working with SketchUp files

Use **File → Open** to start a new document or **File → Import** to place the model into the current document as a group. Save your changes in `.skd` format and keep the original `.skp` file.

The importer reads groups, components, materials, textures, tags, scenes, section planes, guides, dimensions and text. Review the import report and check the geometry. Files from 2020 or earlier can have missing elements that the report does not flag.

- Radius and diameter dimensions, loose 3D lines and dynamic component rules are not imported.
- Perspective-distorted textures are approximated. TIFF, TGA and GIF textures retain only their color.
- The reader runs in a separate process with a five-minute timeout and a 6 GiB allocation limit on 64-bit systems.

## Keyboard shortcuts

| Key | Tool | Tip |
| --- | --- | --- |
| Space | Select | Double-click a face to include its edges. Triple-click to select connected geometry. |
| Shift+Space | Lasso | Drag a freehand outline or click successive corners. |
| L | Line | Close a planar loop to form a face. Draw across a face to split it. |
| R / C | Rectangle / Circle | Hold Ctrl with Rectangle to draw from the center. |
| A | Two-point arc | Double-click between two edges to round a corner. |
| P | Push/Pull | Double-click to repeat the last distance. Ctrl keeps the original face. |
| M | Move | Use Ctrl to make a copy. |
| Q / S / F | Rotate / Scale / Offset | Use the toolbar to mirror a selection. |
| E | Eraser | Shift hides edges. Ctrl softens them. Alt restores and hardens them. |
| B | Paint | Alt picks a material. Ctrl paints matching connected faces. |
| T | Tape measure | Create guides or type a new length after measuring to rescale the model. |
| G / Ctrl+G | Make component / Make group | Double-click to edit, Esc to exit, Ctrl+Shift+G to explode. |
| O / H / Z | Orbit / Pan / Zoom | With Zoom active, enter a field of view such as `35` or a focal length such as `50mm`. |
| K | Back edges | Toggle edges behind faces. |
| Page Up / Page Down | Scenes | Step through saved views. |

Customize shortcuts in **Window → Preferences: shortcuts…**. Change units, precision and snapping increments in **Settings → Units and steps**.

<details>
<summary>Precision drawing, selection and additional tools</summary>

- **Selection.** Drag a box to select multiple items. Ctrl adds, Shift toggles, and Ctrl+Shift removes items.
- **Measurements.** Type a value during an operation or revise it before starting another. Try `250cm`, `3' 6"`, `36s` for circle segments or `2r` for an arc radius. Use `[x;y;z]` for a point and `<x;y;z>` for a displacement.
- **Snapping.** Hover over a point, edge or face to infer alignments. Hold Shift to lock a direction or plane. Right, left and up lock X, Y and Z respectively. Down cycles between parallel and perpendicular to a referenced edge.
- **Axes.** Set an origin, the red direction and the green side, or right-click a face to align the axes to it.
- **Follow Me.** Select a path and click a profile, drag the profile along edges or hold Alt to follow a face perimeter.
- **More tools.** The toolbar includes center and three-point arcs, pie sectors, polygons, freehand drawing, rotated rectangles, a protractor, dimensions, text and 3D text.

</details>

## Groups and components

Group geometry to keep it separate from nearby edges and faces. Use **groups** for independent copies and **components** for repeated parts. For example, edit one window component to update every instance, or choose **Make unique** to change only one window.

Use the Outliner to select, rename, hide, lock or nest objects. Organize tags into folders and assign them in Entity Info. Hidden tags are excluded from selection and snapping.

## Modeling and presentation

- **Solids.** Combine, subtract, trim, intersect or split closed groups, or create an outer shell. Inspect open boundaries and edges shared by too many faces. Intersect Faces draws edges where surfaces meet without deleting geometry.
- **Sections.** Place a section plane on a face and move it through the model. Reverse the cut, align the camera or turn the section into a group. Scenes remember active cuts.
- **Materials.** Paint each side of a face independently. Set texture dimensions and opacity, then use pins to position, rotate and scale the image.
- **Annotations.** Add guides, linked dimensions, leader text, screen labels or solid 3D lettering. A dimension turns red if it loses its reference.
- **Views.** Choose standard views, parallel projection or two-point perspective. Save camera positions and styles as scenes. Adjust shadows by date, time and location, or use fog, X-ray, wireframe and sketch effects.
- **Recovery.** SketchDown backs up unsaved work every two minutes and offers recovery on the next launch after a crash.

## Build from source

Install [Rust](https://rustup.rs/) 1.95 or later. A standard Cargo build requires OpenGL 3.3 and does not bundle Mesa.

```sh
git clone https://github.com/gumusayadem9-cmd/sketch-down.git
cd sketch-down
cargo run --release
cargo run --release -- house.skd
```

Run the tests or the optional performance benchmarks with Cargo.

```sh
cargo test --locked
cargo test --release --locked -- --ignored --nocapture speed
```

For packaged builds, see [Windows Build](.github/workflows/windows.yml) and [macOS DMG](.github/workflows/mac.yml). The [Windows Test](.github/workflows/windows-test.yml) workflow checks the latest published executables.

### Publishing a release

Update the package version in `Cargo.toml` and `Cargo.lock`. Push a matching tag such as `v0.1.3`, or update `.github/release-version` to that tag in the final commit pushed to main. Use one trigger per release. The [release workflow](.github/workflows/release.yml) runs tests and both packaging workflows before publishing four downloads, license notices and SHA-256 checksums. Regular pushes to main and pull requests run tests only.

<details>
<summary>Source tree</summary>

| Location | Responsibility |
| --- | --- |
| `src/model.rs`, `src/model/` | Geometry, topology, push/pull and transformations |
| `src/doc.rs`, `src/doc/` | Documents, groups, components and serialization |
| `src/frame.rs`, `src/geom.rs`, `src/section.rs` | Coordinates, triangulation and section cuts |
| `src/render.rs`, `src/gl.rs`, `src/camera.rs` | Rendering, OpenGL and camera controls |
| `src/look.rs`, `src/sun.rs`, `src/page.rs` | Styles, lighting and saved scenes |
| `src/app/` | Tools, snapping, panels and menus |
| `src/material.rs`, `src/note.rs`, `src/fonts.rs`, `src/tags.rs` | Materials, annotations, fonts and tags |
| `src/import/`, `src/export/` | File readers and writers |
| `src/units.rs`, `src/icons.rs` | Measurement input and interface icons |
| `src/windows_graphics.rs`, `installer/` | Windows graphics fallback and release packaging |

See the [architecture guide](docs/MIMARI.md) (in Turkish) for details on adding tools and panels.

</details>

## Feedback

[Open an issue](https://github.com/gumusayadem9-cmd/sketch-down/issues/new) with your operating system, SketchDown version, steps to reproduce the problem and what you expected to happen. For graphics issues, include your GPU model. Share only files you have permission to publish.

## License

SketchDown is licensed under the [MIT License](LICENSE). See the [third-party notices][notices] and [SKP test fixture credits](src/import/skp/samples/README.md) for dependencies and sample files.

SketchUp is a trademark of Trimble Inc. SketchDown is independent of Trimble and is not endorsed by it.

[setup]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Setup-x64.exe
[portable]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Portable.exe
[apple]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-AppleSilicon.dmg
[intel]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SketchDown-Intel.dmg
[checksums]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/SHA256SUMS.txt
[notices]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest/download/THIRD-PARTY.txt
[release]: https://github.com/gumusayadem9-cmd/sketch-down/releases/latest
