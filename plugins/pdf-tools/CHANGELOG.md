# Changelog

## 1.1.0

- Stamp / Watermark PDF: draws a centred text stamp over all or selected pages, level on rotated pages, without touching shared resources.
- Rotate, stamp and metadata edits append to the original file instead of rebuilding it, so bookmarks, forms, tags and page labels stay intact; split, extract and merge carry them over from the first document.
- Text extraction and search read fonts' ToUnicode maps, so text in most modern PDFs is found.
- Stamps are centred with the real Helvetica-Bold widths and accept € and the other Windows-1252 symbols.

## 1.0.0

- Initial release with offline PDF inspection, merge, split/extract, page rotation, text extraction (with pure-JS Flate decoding), and Info metadata editing.
