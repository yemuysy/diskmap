# DiskMap

[简体中文](README.zh-CN.md) · Windows x64 · Rust + Tauri · [MIT](LICENSE)

Find the largest folders and files inside a directory you choose. DiskMap reads file-system metadata and keeps the results in memory. It never deletes or moves your files. There is no background scan or login item.

![DiskMap folder view with synthetic sample data](docs/en.png)

*Interface preview with simulated data, including a read error.*

## Use

1. Extract the entire Windows ZIP to a writable application folder. Keep the bundled files together and open `DiskMap.exe`. The desktop build uses Microsoft Edge WebView2.
2. Choose a local folder with **Choose folder…** or **Ctrl+O**. Cancel the picker to keep the current results. Starting another scan replaces them. **Esc** requests cancellation once scanning begins. A running file-system operation can delay cancellation.
3. Select a folder to go deeper, or **Up** / **Alt+Left** to go back. **Large files** ranks files across the chosen root. Select a ranked file to see its containing folder inside DiskMap. Results are paginated in groups of 100.
4. Switch between **Logical size** and **Allocated space** to sort largest first. Shares use the current folder as the denominator, or the root in **Large files**. Hover over a size for exact bytes.
5. Open **Settings…** with **Ctrl+,** to choose system language, Simplified Chinese or English, and binary or decimal units. Only these preferences are saved by the app. **Clear results** or closing the window releases the inventory.

## Reading the totals

- Logical size sums file lengths. Allocated space sums the file-system allocation for each counted file. Sparse files, compression, shared blocks, directory metadata and other streams can change the actual space used or freed. Keep other disk tools until results meet your needs.
- Hard links count once at the first path encountered. That path can vary between scans. Symlinks, junctions, reparse points and special entries are skipped. Windows requires local volumes with extended directory identifiers. Unsupported volumes, inaccessible roots and links in the selected path can prevent scanning.
- The Windows scanner temporarily holds directory handles while traversing each branch. A concurrent rename may have to wait. The scan is a live observation. Files can change while it runs.
- Check **Coverage** for skipped entries, duplicate references and errors. Partial totals may omit unreadable folders. The app descends up to 96 directory levels and bounds the inventory to 300,000 nodes including the root and 24 MiB of entry names. Select a smaller folder when limits are reached.

## Development

Use current stable Rust. The core builds independently. The desktop target needs the native Tauri 2 build prerequisites for Windows.

```sh
cargo test --locked
node scripts/check.cjs
cargo build --locked --release --features desktop --bin DiskMap
```

For optional offline UI tests, make Playwright available locally and run `node tests/browser.cjs`. Set `DISKMAP_PLAYWRIGHT` to a local module path and `DISKMAP_BROWSER` to a Chromium executable if needed. The browser uses simulated scan replies.

Main-branch pushes and pull requests run the checks and produce a Windows ZIP. A matching stable `vX.Y.Z` tag also publishes the ZIP and `SHA256SUMS.txt` after both jobs pass. Verify the archive before extracting it.
