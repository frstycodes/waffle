// A fenced code block's language: the name its tooltip shows and the file-type icon beside Copy.
use super::*;

// The icon drawn when a language has none of its own.
const PLAIN: &str = "icons/files/code.svg";

// The bundled file-type icons, by the stem a `LANGUAGES` row names. GAP: only the plain code icon is bundled so far;
// a language whose stem is missing here draws it too.
pub(crate) const ICONS: [(&str, &[u8]); 1] = [(PLAIN, include_bytes!("../../../assets/icons/files/code.svg"))];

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
        .child(ui::row().id(SharedString::from(format!("code-lang-{tip}"))).flex_none().size(px(COPY_BUTTON)).justify_center().text_color(palette::muted(cx)).tooltip(ui::Tooltip::text(tip)).child(gpui_kit::svg().path(language.icon).size(ui::ICON_LG)))
        .child(copy)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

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
