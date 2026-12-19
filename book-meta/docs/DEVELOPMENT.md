# book-meta development

Build and test.

[Back to README](../README.md)

## Build and test

```sh
cargo build --release
cargo test
```

Tests run offline. The OCR test skips itself if tesseract is not installed.


## Re-recording the demo

```sh
cargo build --release && vhs docs/images/demo.tape
```
