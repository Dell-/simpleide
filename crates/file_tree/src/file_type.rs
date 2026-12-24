//! The file types the tree knows by name, each with a coloured icon. The icons are a part of Material Icon Theme (MIT, the
//! licence is beside them in `icons/`), each given the size it is drawn at.

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

pub struct FileType {
    /// The icon's name in the theme.
    pub icon: &'static str,
    pub svg: &'static [u8],
    /// Whole file names, lowercase.
    names: &'static [&'static str],
    /// Lowercase, without the dot.
    extensions: &'static [&'static str],
}

macro_rules! file_types {
    ($($icon:literal: [$($name:literal),*], [$($extension:literal),*];)*) => {
        &[$(FileType {
            icon: $icon,
            svg: include_bytes!(concat!("../icons/", $icon, ".svg")),
            names: &[$($name),*],
            extensions: &[$($extension),*],
        }),*]
    };
}

pub const FILE_TYPES: &[FileType] = file_types! {
    "rust": [], ["rs"];
    "html": [], ["html", "htm", "xhtml"];
    "css": [], ["css"];
    "sass": [], ["scss", "sass"];
    "less": [], ["less"];
    "javascript": [], ["js", "mjs", "cjs"];
    "react": [], ["jsx"];
    "typescript": [], ["ts", "mts", "cts"];
    "react_ts": [], ["tsx"];
    "python": [], ["py", "pyi", "pyw"];
    "json": [], ["json", "jsonc", "json5", "jsonl"];
    "yaml": [], ["yaml", "yml"];
    "toml": [], ["toml"];
    "markdown": [], ["md", "markdown", "mdx"];
    "readme": ["readme", "readme.md", "readme.txt"], [];
    "license": ["license", "license.md", "license.txt", "licence", "copying"], [];
    "changelog": ["changelog.md", "changelog"], [];
    "console": [".bashrc", ".zshrc", ".profile", ".bash_profile"], ["sh", "bash", "zsh", "fish", "bat", "cmd", "awk"];
    "powershell": [], ["ps1", "psm1"];
    "database": [], ["sql", "db", "sqlite", "sqlite3"];
    "image": [], ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif"];
    "svg": [], ["svg"];
    "xml": [], ["xml", "xsd", "xsl", "xslt", "plist"];
    "c": [], ["c"];
    "h": [], ["h"];
    "cpp": [], ["cpp", "cc", "cxx"];
    "hpp": [], ["hpp", "hh", "hxx"];
    "go": [], ["go"];
    "go-mod": ["go.mod", "go.sum"], [];
    "java": [], ["java"];
    "jar": [], ["jar"];
    "kotlin": [], ["kt", "kts"];
    "php": [], ["php"];
    "ruby": ["gemfile", "rakefile"], ["rb"];
    "lua": [], ["lua"];
    "swift": [], ["swift"];
    "csharp": [], ["cs"];
    "fsharp": [], ["fs", "fsx"];
    "vue": [], ["vue"];
    "svelte": [], ["svelte"];
    "astro": [], ["astro"];
    "dart": [], ["dart"];
    "zig": [], ["zig"];
    "elixir": [], ["ex", "exs"];
    "erlang": [], ["erl"];
    "haskell": [], ["hs"];
    "scala": [], ["scala"];
    "clojure": [], ["clj", "cljs"];
    "r": [], ["r"];
    "julia": [], ["jl"];
    "perl": [], ["pl", "pm"];
    "terraform": [], ["tf", "tfvars"];
    "proto": [], ["proto"];
    "graphql": [], ["graphql", "gql"];
    "table": [], ["csv", "tsv", "xls", "xlsx", "ods"];
    "word": [], ["doc", "docx", "odt", "rtf"];
    "powerpoint": [], ["ppt", "pptx", "odp"];
    "pdf": [], ["pdf"];
    "document": [], ["txt"];
    "log": [], ["log"];
    "lock": [], ["lock"];
    "zip": [], ["zip", "tar", "gz", "tgz", "7z", "rar", "xz", "bz2", "zst"];
    "audio": [], ["mp3", "wav", "ogg", "flac", "m4a", "opus"];
    "video": [], ["mp4", "mkv", "webm", "mov", "avi"];
    "font": [], ["ttf", "otf", "woff", "woff2"];
    "key": [], ["pem", "key", "pub"];
    "certificate": [], ["crt", "cer"];
    "settings": [".editorconfig"], ["ini", "conf", "cfg", "properties"];
    "tune": [".env", ".env.local", ".env.example"], ["env"];
    "git": [".gitignore", ".gitattributes", ".gitmodules"], [];
    "diff": [], ["diff", "patch"];
    "docker": ["dockerfile", "docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml", ".dockerignore"], ["dockerfile"];
    "makefile": ["makefile", "gnumakefile"], ["mk"];
    "cmake": ["cmakelists.txt"], ["cmake"];
    "gradle": [], ["gradle"];
    "nodejs": ["package.json", "package-lock.json"], [];
    "npm": [".npmrc"], [];
    "yarn": ["yarn.lock"], [];
    "pnpm": ["pnpm-lock.yaml"], [];
    "tsconfig": ["tsconfig.json"], [];
    "jupyter": [], ["ipynb"];
    "webassembly": [], ["wasm"];
    "assembly": [], ["asm", "s"];
    "nix": [], ["nix"];
    "vim": [".vimrc"], ["vim"];
    "tex": [], ["tex"];
    "godot": [], ["gd"];
    "godot-assets": ["project.godot"], ["tscn", "tres"];
    "blender": [], ["blend"];
    "3d": [], ["glb", "gltf", "obj", "stl", "fbx"];
    "exe": [], ["exe", "msi"];
    "dll": [], ["so", "dll", "dylib"];
};

static BY_NAME: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| places(|file_type| file_type.names));
static BY_EXTENSION: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| places(|file_type| file_type.extensions));

fn places(of: fn(&FileType) -> &'static [&'static str]) -> HashMap<&'static str, usize> {
    let types = FILE_TYPES.iter().enumerate();
    types.flat_map(|(place, file_type)| of(file_type).iter().map(move |word| (*word, place))).collect()
}

/// The place in `FILE_TYPES` of the type of a file with this name: a whole name goes before an extension.
pub fn file_type(name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    let by_extension = || BY_EXTENSION.get(Path::new(&name).extension()?.to_str()?);
    BY_NAME.get(name.as_str()).or_else(by_extension).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(name: &str) -> Option<&'static str> {
        file_type(name).map(|place| FILE_TYPES[place].icon)
    }

    // Breaks (bug): a known file has no icon or another type's, the case of its name matters, or a whole name loses to
    // the extension.
    #[test]
    fn a_name_goes_before_an_extension_and_the_case_does_not_matter() {
        for (name, expected) in [
            ("main.rs", "rust"),
            ("INDEX.HTML", "html"),
            ("notes.md", "markdown"),
            ("README.md", "readme"),
            ("package.json", "nodejs"),
            ("data.json", "json"),
            ("Dockerfile", "docker"),
            (".gitignore", "git"),
            ("archive.tar.gz", "zip"),
        ] {
            assert_eq!(icon(name), Some(expected), "{name}");
        }
    }

    // Breaks (bug): a file of no known type gets some icon.
    #[test]
    fn an_unknown_file_has_no_type() {
        for name in ["a.sample", "rs", "html", ".rs", "a.", ""] {
            assert_eq!(icon(name), None, "{name:?}");
        }
    }

    // Breaks (bug): one word is listed for two types, so the order of the list decides the icon.
    #[test]
    fn no_word_belongs_to_two_types() {
        let names: usize = FILE_TYPES.iter().map(|file_type| file_type.names.len()).sum();
        let extensions: usize = FILE_TYPES.iter().map(|file_type| file_type.extensions.len()).sum();
        assert_eq!((BY_NAME.len(), BY_EXTENSION.len()), (names, extensions));
    }
}
