use std::fs::File;
use std::io::Read;
use std::path::Path;

const SNIFF_BYTES: usize = 8192;

const BINARY_ASSET_EXTENSIONS: &[&str] = &[
    // Images & design files
    "png", "jpg", "jpeg", "jfif", "gif", "webp", "avif", "jxl", "bmp", "ico", "icns", "cur",
    "ani", "tif", "tiff", "heic", "heif", "psd", "ai", "sketch", "fig", "xd", "xcf", "indd",
    "cdr", "eps", "raw", "cr2", "nef", "dng", "arw", "orf", "rw2", "exr", "hdr", "tga", "dds",
    "ktx", "ktx2", "astc", "pvr", "jp2", "j2k", "wmf", "emf",
    // Video
    "mp4", "mov", "webm", "mkv", "avi", "wmv", "flv", "m4v", "mpeg", "mpg", "3gp", "ogv", "vob",
    // Audio
    "mp3", "wav", "ogg", "flac", "aac", "m4a", "m4b", "m4p", "wma", "opus", "aiff", "amr", "ape",
    "caf", "mid", "midi",
    // Fonts
    "woff", "woff2", "ttf", "otf", "eot",
    // Documents & e-books
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "epub",
    // 3D & game assets
    "glb", "fbx", "blend", "dae", "stl", "ply", "3ds", "unitypackage", "uasset", "umap", "swf",
    "fla", "riv",
    // Archives, installers & packages
    "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst", "lz4", "cab", "dmg", "pkg",
    "deb", "rpm", "apk", "ipa", "iso", "img", "msi", "appimage", "vsix", "nupkg", "whl", "egg",
    "crx", "xpi",
    // Compiled binaries, object files & bytecode
    "exe", "dll", "so", "dylib", "a", "o", "obj", "lib", "pdb", "class", "jar", "war", "ear",
    "pyc", "pyo", "wasm", "node", "beam", "rlib", "rmeta",
    // Databases, ML weights & binary datasets
    "sqlite", "sqlite3", "db", "mdb", "parquet", "feather", "arrow", "h5", "hdf5", "onnx", "pt",
    "pth", "ckpt", "safetensors", "gguf", "ggml", "bin", "dat", "pkl", "pickle", "npy", "npz",
];

/// Returns true if the path has a known binary media, asset, archive, compiled,
/// or model-weight file extension.
pub fn is_binary_asset_path(rel: &Path) -> bool {
    let Some(ext) = rel.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    BINARY_ASSET_EXTENSIONS.contains(&lower.as_str())
}

/// Sniffs up to 8 KB of a regular file for NUL bytes (matching git's binary
/// heuristic), allowing UTF-16 BOM text files.
pub fn has_binary_content(full_path: &Path) -> bool {
    let Ok(mut file) = File::open(full_path) else {
        return false;
    };
    let mut buf = [0u8; SNIFF_BYTES];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    let sample = &buf[..n];
    if sample.len() >= 2 && matches!((sample[0], sample[1]), (0xFF, 0xFE) | (0xFE, 0xFF)) {
        return false;
    }
    sample.contains(&0)
}
