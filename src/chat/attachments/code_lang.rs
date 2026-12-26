// A fenced code block's language: the name its tooltip shows and the file-type icon beside Copy.
use super::*;

// The icon drawn when a language has none of its own.
const PLAIN: &str = "icons/files/code.svg";

// The bundled file-type icons, by the stem a `LANGUAGES` row names: the Symbols icon theme's file icons
// (MIT, assets/icons/files/LICENSE-symbols), drawn in their own colours.
pub(crate) const ICONS: [(&str, &[u8]); 25] = [
    (PLAIN, include_bytes!("../../../assets/icons/files/code.svg")),
    ("icons/files/rust.svg", include_bytes!("../../../assets/icons/files/rust.svg")),
    ("icons/files/ts.svg", include_bytes!("../../../assets/icons/files/ts.svg")),
    ("icons/files/js.svg", include_bytes!("../../../assets/icons/files/js.svg")),
    ("icons/files/python.svg", include_bytes!("../../../assets/icons/files/python.svg")),
    ("icons/files/go.svg", include_bytes!("../../../assets/icons/files/go.svg")),
    ("icons/files/c.svg", include_bytes!("../../../assets/icons/files/c.svg")),
    ("icons/files/cpp.svg", include_bytes!("../../../assets/icons/files/cpp.svg")),
    ("icons/files/csharp.svg", include_bytes!("../../../assets/icons/files/csharp.svg")),
    ("icons/files/java.svg", include_bytes!("../../../assets/icons/files/java.svg")),
    ("icons/files/kotlin.svg", include_bytes!("../../../assets/icons/files/kotlin.svg")),
    ("icons/files/swift.svg", include_bytes!("../../../assets/icons/files/swift.svg")),
    ("icons/files/ruby.svg", include_bytes!("../../../assets/icons/files/ruby.svg")),
    ("icons/files/php.svg", include_bytes!("../../../assets/icons/files/php.svg")),
    ("icons/files/shell.svg", include_bytes!("../../../assets/icons/files/shell.svg")),
    ("icons/files/html.svg", include_bytes!("../../../assets/icons/files/html.svg")),
    ("icons/files/css.svg", include_bytes!("../../../assets/icons/files/css.svg")),
    ("icons/files/json.svg", include_bytes!("../../../assets/icons/files/json.svg")),
    ("icons/files/toml.svg", include_bytes!("../../../assets/icons/files/toml.svg")),
    ("icons/files/sql.svg", include_bytes!("../../../assets/icons/files/sql.svg")),
    ("icons/files/markdown.svg", include_bytes!("../../../assets/icons/files/markdown.svg")),
    ("icons/files/lua.svg", include_bytes!("../../../assets/icons/files/lua.svg")),
    ("icons/files/diff.svg", include_bytes!("../../../assets/icons/files/diff.svg")),
    ("icons/files/xml.svg", include_bytes!("../../../assets/icons/files/xml.svg")),
    ("icons/files/yaml.svg", include_bytes!("../../../assets/icons/files/yaml.svg")),
];

// Fence tags that mean one language: their display name and the icon stem it takes.
const LANGUAGES: [(&[&str], &str, &str); 24] = [
    (&["rust", "rs"], "Rust", "rust"),
    (&["typescript", "ts", "tsx"], "TypeScript", "ts"),
    (&["javascript", "js", "jsx", "mjs", "cjs", "node"], "JavaScript", "js"),
    (&["python", "py", "python3"], "Python", "python"),
    (&["go", "golang"], "Go", "go"),
    (&["c"], "C", "c"),
    (&["cpp", "c++", "cc", "cxx", "hpp"], "C++", "cpp"),
    (&["csharp", "cs", "c#"], "C#", "csharp"),
    (&["java"], "Java", "java"),
    (&["kotlin", "kt"], "Kotlin", "kotlin"),
    (&["swift"], "Swift", "swift"),
    (&["ruby", "rb"], "Ruby", "ruby"),
    (&["php"], "PHP", "php"),
    (&["sh", "bash", "zsh", "shell", "console", "shellscript"], "Shell", "shell"),
    (&["html", "htm"], "HTML", "html"),
    (&["css", "scss", "sass"], "CSS", "css"),
    (&["json", "jsonc"], "JSON", "json"),
    (&["yaml", "yml"], "YAML", "yaml"),
    (&["toml"], "TOML", "toml"),
    (&["sql"], "SQL", "sql"),
    (&["md", "markdown"], "Markdown", "markdown"),
    (&["lua"], "Lua", "lua"),
    (&["diff", "patch"], "Diff", "diff"),
    (&["xml"], "XML", "xml"),
];

// What the corner shows for a fence tag: its name for the tooltip, and the icon's asset path.
pub(crate) struct Language {
    pub name: String,
    pub icon: &'static str,
}

// Every named language, by the tag that means it.
pub(crate) fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().map(|(tags, name, _)| (tags[0], *name))
}

// The tag a file extension means.
pub(crate) fn tag_for(ext: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(tags, _, _)| tags.contains(&ext)).map(|(tags, _, _)| tags[0])
}

pub(crate) fn language(tag: &str) -> Language {
    let lower = tag.trim().to_ascii_lowercase();
    let Some((_, name, stem)) = LANGUAGES.iter().find(|(aliases, _, _)| aliases.contains(&lower.as_str())) else {
        return Language { name: tag.trim().to_owned(), icon: PLAIN };
    };
    let icon = ICONS.iter().map(|(path, _)| *path).find(|path| path.rsplit('/').next().is_some_and(|file| file.strip_suffix(".svg") == Some(*stem))).unwrap_or(PLAIN);
    Language { name: (*name).to_owned(), icon }
}

// The corner of a code block: its language's icon (named by a tooltip) beside Copy. A block with no language shows Copy alone.
pub(crate) fn code_actions(lang: Option<SharedString>, code: String, copied: bool, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let copy = copy_button(code, copied, this, cx);
    let Some(tag) = lang.filter(|l| !l.trim().is_empty()) else { return copy };
    let language = language(&tag);
    let tip = SharedString::from(language.name);
    ui::row()
        .gap_0p5()
        .child(ui::row().id(SharedString::from(format!("code-lang-{tip}"))).flex_none().size(px(COPY_BUTTON)).justify_center().text_color(palette::muted(cx)).tooltip(ui::Tooltip::text(tip)).child(language_icon(language.icon)))
        .child(copy)
        .into_any_element()
}

// The plain icon is a glyph tinted like text; a language's own icon keeps its colours.
fn language_icon(path: &'static str) -> AnyElement {
    if path == PLAIN {
        return gpui_kit::svg().path(path).size(ui::ICON_LG).into_any_element();
    }
    gpui_kit::img(path).size(ui::ICON_LG).flex_none().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_its_own_icon() {
        for (_, _, stem) in LANGUAGES {
            assert_ne!(language(stem).icon, PLAIN, "{stem} has no bundled icon");
        }
    }

    #[test]
    fn aliases_name_one_language() {
        for tag in ["rs", "Rust", " RUST "] {
            assert_eq!(language(tag).name, "Rust");
        }
        assert_eq!(language("tsx").name, "TypeScript");
        assert_eq!(language("bash").name, "Shell");
        assert_eq!(language("zsh").name, language("sh").name);
    }

    #[test]
    fn an_unknown_language_keeps_its_name_and_the_plain_icon() {
        let unknown = language("brainfuck");
        assert_eq!((unknown.name.as_str(), unknown.icon), ("brainfuck", PLAIN));
    }
}
