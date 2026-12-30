# Command line

[← Back to README](../README.md)

## CLI examples

```sh
rile gui photo.jpg
rile formats png --json
rile engines
rile presets
rile convert "*.png" --to webp --quality 80 -o converted
rile convert photos --recursive --preset web-small
rile convert a.jpg b.png notes.txt --to pdf --merge
rile convert report.pdf --to png --pages "1-4,8" --dpi 160
rile convert report.pdf --to pdf --pages "odd reverse" --split-every 2
rile convert report.pdf --to pdf --split-parts 3 --zip
rile convert scans --to pdf --merge --sort name
rile convert photo.heic --to avif --quality 85
rile convert notes.txt --to epub
rile convert table.csv --to xlsx
rile convert report.docx --to txt --json
rile convert movie.mp4 --to mp3
rile convert movie.mp4 --to jpg --frame-at 12.5 --quality 90
rile convert movie.mp4 --to png --all-frames --start 5 --end 8
rile convert movie.mp4 --to webp --every-seconds 2 --width 1280
rile convert movie.mp4 --to jpg --every-frames 30 --zip
rile convert folder notes.txt --to zip
rile convert folder --to 7z
rile convert folder.7z --to rar
rile convert folder.rar --to extract
rile convert archive.tar.gz --to extract
rile watch inbox --to pdf --recursive --settle 5
rile help convert
```

Video-to-image commands require an explicit frame mode. Times are in seconds. The same flags work with CLI watches.

By default the output goes next to the source. A collision adds a number starting at `(2)`. Use `--skip` to leave existing results untouched or `--overwrite` to replace existing output files. Batch inputs are protected, including same-format conversions. A temporary directory in the destination holds work in progress. Each completed file is published separately. An interruption can leave already published outputs in place.

`--jobs` accepts 1 to 16 workers, default 2. Use `--keep-dates` to copy the source modification time. A width or height of zero in the desktop options means no limit. The CLI accepts positive pixel limits. Resizing keeps the aspect ratio and never enlarges. Quality 100 selects lossless WebP and lossless RGB embedding for image PDFs.

`convert --json` prints a final report on stdout with per-job completion events on stderr. Add `--quiet` to suppress the events. A combined archive or merged PDF counts as one job. Exit codes are 0 for success or skips, 1 for failed or cancelled jobs, 2 for usage or input errors and 3 for no matching files.

The watcher waits for new or changed files to settle and mirrors subfolders into `converted` or `-o`. It excludes output and originals folders and skips common partial-download names. `--existing` includes current files at launch. `--move-originals` also processes existing files and explicitly moves successfully converted sources to `originals` using hard links. If linking fails or a destination exists, the source remains in place. Stop with Ctrl+C. Watch mode emits line-delimited events with `--json`.
