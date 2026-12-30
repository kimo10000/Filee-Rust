# Development

[← Back to README](../README.md)

## Build and test

Install the current stable Rust toolchain, Cargo, a C compiler for libwebp and standard platform build tools. Windows MSVC builds use the Visual Studio C++ tools. Linux builds use pkg-config and a C toolchain. macOS builds use Xcode command-line tools. The first build fetches dependencies from crates.io.

```sh
cargo build --release --locked
cargo run --release --locked -- gui
cargo run --release --locked -- convert photo.png --to webp
cargo build --release --locked --no-default-features --bin rile
cargo test --release --locked
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
```

Use a normal default-feature build for the desktop app. The no-default-features build produces a CLI-only executable with the same name. The repository includes a GitHub Actions build matrix for Windows, Linux and macOS.

The Windows release uses [Inno Setup](https://jrsoftware.org/isinfo.php). Its solid LZMA2 archive contains both Rile executables, the engine index and license notices. Staging omits unrelated command-line tools, interactive editing resources, grammar checks, spelling suggestions and most toolbar themes. Seven separate engine packs keep the document filters, fonts, hyphenation files and both OCR models with the relevant tool. Setup requests NTFS compression for installed files where supported.

The [release workflow](https://github.com/kimo10000/Rile/blob/main/.github/workflows/ci.yml) uses Windows x64, Python 3.11 or later, the Windows SDK, 7-Zip and Inno Setup with SHA-256 file verification. These tools run on the build machine. The [delta builder](https://github.com/kimo10000/Rile/blob/main/packaging/build_delta.py) compares the staged payload with a clean installation of the pinned previous release. It uses Windows MSDelta to reconstruct and verify each changed binary before packaging. A release must pass a clean installation and an upgrade test. The upgrade checks the final contents against the full build, rejects a damaged base and verifies that unchanged application files and engine files keep their identities and timestamps. The public download test drives the update button in a test host inside an actual v0.4.7 installation.

Pushes to `release/v0.4.8` run the full installer and incremental upgrade checks. Only the existing release or reverify path on `main` can publish. The v0.4.8 tests exercise startup migration during both kinds of upgrade, a failed patch, a clean installation and uninstall. Tests with disposable registry keys cover Windows approval states, unrelated commands and other copies.

## File Explorer integration

Setup registers **Convert with Rile** under `HKCU\Software\Classes\*\shell\Rile.Convert` and its per-user COM class. The classic verb uses `MultiSelectModel=Player` with an `IDropTarget` local server. Explorer passes a single shell data object for the selection. When Rile is closed, the launcher extracts local files and opens the same batch editor as `rile gui <files>`. When Rile is running, its tray handles the selection in the existing window. Only the registered launcher can claim the verb. The Windows test sends single and multiple files across COM apartments and checks that no conversion starts. Setup removes the verb and class on uninstall.

The [Windows 11 primary menu](https://blogs.windows.com/windowsdeveloper/2021/07/19/extending-the-context-menu-and-share-dialog-in-windows-11/) requires an `IExplorerCommand` handler and app identity. For an existing Win32 installer, a sparse package can supply that identity. This release uses the classic menu under **Show more options**.

## Preparing a release

For a new release, pin the previous **full** installer version and SHA-256 in [build_setup.py](https://github.com/kimo10000/Rile/blob/main/packaging/build_setup.py) and update the release version in Cargo and the workflow. Subsequent patches follow the filename `Rile-<target>-Windows-x64-From-<base>.exe`. The complete installer uses `Rile-<target>-Windows-x64-Setup.exe`. Rile selects only a smaller patch with an exact version match and a verified GitHub release asset.

The tests check the format catalog, local presets, output protection, watcher behavior, simulated desktop input and cursor-wheel rendering. The Windows installer tests run two WAV-to-MP3 drops with the installed FFmpeg. They check that the percentage advances, the popup closes before History receives the result, and clicking Cancel leaves only the original WAV. They also decode exported media, check frame counts and dimensions, and verify that invalid ranges and name collisions leave existing files intact. Separate tests cover cancellation cleanup, file replacement, links, older history records and folders with extra user files. Windows tests toggle **Start with Windows**, detect and fix an outdated path in an isolated registry key, launch the repaired command twice, check that no windows appear and verify clean exit. Other tests cover disabled startup, missing files, conflicting commands and changed entries. They also cover closing to the tray, the native popup with simulated pointer input, the tray callback and a Shell data object passed through the OLE drop target. Tray registration and restart recovery are checked when the session has an Explorer tray. On an interactive GitHub-hosted Windows desktop, a separate test uses a disposable image to exercise Ctrl input, a canceled OLE drag outside the wheel and a successful JPEG conversion. It never sends input on a developer machine. Real Explorer sessions, multiple monitors and file dialogs still need desktop testing.

## Differences from upstream

Windows has a native tray and independent drop window. X11 and macOS use a floating viewport while the app stays open. Wayland uses Home. This version accepts local paths only. Conversion from arbitrary web URLs, cloud services, translations, signing, camera RAW development, legacy HWP, CAD, 3D and GIS converters are outside this release. Some conversions use text reflow and the programs listed above. The format catalog reports which routes are available on this machine.
